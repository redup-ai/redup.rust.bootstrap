//! Топология службы: exchange'и, очереди и биндинги, объявляемые кодом.

use std::fmt;

use crate::binding::MqBinding;
use crate::error::MqError;
use crate::exchange::{MqExchange, MqExchangeType};
use crate::queue::{MqQueue, MqQueueBuilder, MqQueueKind};
use crate::value::MqArguments;

/// Предел имени AMQP в байтах.
const MAX_NAME_LENGTH: usize = 255;
/// Префикс имён, зарезервированный брокером.
const RESERVED_PREFIX: &str = "amq.";

/// Описание топологии службы — то, что принадлежит коду, а не конфигурации.
///
/// Заполняется при сборке службы и той же командой ручного объявления топологии утилиты службы,
/// чтобы оба пути объявляли одно и то же. Пустое описание допустимо: служба может только
/// публиковать в чужие exchange'и или потреблять чужие очереди.
#[derive(Debug, Clone, Default)]
pub struct MqSetup {
    exchanges: Vec<MqExchange>,
    queues: Vec<MqQueue>,
    bindings: Vec<MqBinding>,
}

impl MqSetup {
    /// Пустая топология.
    pub fn new() -> Self {
        Self::default()
    }

    /// Объявить exchange (durable, не auto-delete).
    ///
    /// # Ошибки
    ///
    /// [`MqError::Setup`] — имя пустое, длиннее 255 байт, содержит NUL или начинается с `amq.`,
    /// либо такой exchange уже объявлен.
    pub fn exchange(self, name: &str, kind: MqExchangeType) -> Result<Self, MqError> {
        self.exchange_with_arguments(name, kind, MqArguments::new())
    }

    /// Объявить exchange с аргументами (например, `alternate-exchange`).
    ///
    /// # Ошибки
    ///
    /// [`MqError::Setup`] — то же, что у [`MqSetup::exchange`], плюс недопустимое имя аргумента.
    pub fn exchange_with_arguments(
        mut self,
        name: &str,
        kind: MqExchangeType,
        arguments: MqArguments,
    ) -> Result<Self, MqError> {
        validate_name(name, "exchange")?;
        validate_arguments(&arguments, "exchange", name)?;
        if self
            .exchanges
            .iter()
            .any(|exchange| exchange.name() == name)
        {
            return Err(MqError::Setup(format!(
                "Exchange '{name}' is already declared."
            )));
        }
        self.exchanges
            .push(MqExchange::new(name.to_owned(), kind, arguments));
        Ok(self)
    }

    /// Объявить очередь (durable, не exclusive, не auto-delete) и настроить её билдером.
    ///
    /// # Ошибки
    ///
    /// [`MqError::Setup`] — недопустимое имя, противоречивая настройка или повтор имени с учётом
    /// производных очередей `{queue}.dlq` и `{queue}.retry`.
    pub fn queue<F>(mut self, name: &str, configure: F) -> Result<Self, MqError>
    where
        F: FnOnce(MqQueueBuilder) -> MqQueueBuilder,
    {
        validate_name(name, "queue")?;
        let builder = configure(MqQueueBuilder::new(name));
        let (main, derived) = builder.complete().map_err(MqError::Setup)?;
        for queue in std::iter::once(&main).chain(derived.iter()) {
            validate_name(queue.name(), "queue")?;
            validate_arguments(queue.arguments(), "queue", queue.name())?;
            if let Some(existing) = self
                .queues
                .iter()
                .find(|known| known.name() == queue.name())
            {
                let reason = match existing.kind() {
                    MqQueueKind::Main => "the queue is already declared.".to_owned(),
                    kind => format!(
                        "the name is taken by a derived queue of '{}' ({}).",
                        existing.owner().unwrap_or_default(),
                        kind.as_str()
                    ),
                };
                return Err(MqError::Setup(format!(
                    "Queue '{}': {reason}",
                    queue.name()
                )));
            }
        }
        self.queues.push(main);
        self.queues.extend(derived);
        Ok(self)
    }

    /// Привязать очередь к exchange'у; оба должны быть объявлены в этом описании.
    ///
    /// # Ошибки
    ///
    /// [`MqError::Setup`] — очередь или exchange не объявлены, routing key длиннее 255 байт
    /// или содержит NUL, либо такой биндинг уже объявлен.
    pub fn bind(self, queue: &str, exchange: &str, routing_key: &str) -> Result<Self, MqError> {
        self.bind_with_arguments(queue, exchange, routing_key, MqArguments::new())
    }

    /// Привязать очередь к exchange'у с аргументами (для headers-exchange).
    ///
    /// # Ошибки
    ///
    /// [`MqError::Setup`] — то же, что у [`MqSetup::bind`], плюс недопустимое имя аргумента.
    pub fn bind_with_arguments(
        mut self,
        queue: &str,
        exchange: &str,
        routing_key: &str,
        arguments: MqArguments,
    ) -> Result<Self, MqError> {
        if self.queues.iter().all(|known| known.name() != queue) {
            return Err(MqError::Setup(format!(
                "Cannot bind: queue '{queue}' is not declared in this topology."
            )));
        }
        if self.exchanges.iter().all(|known| known.name() != exchange) {
            return Err(MqError::Setup(format!(
                "Cannot bind: exchange '{exchange}' is not declared in this topology."
            )));
        }
        if routing_key.len() > MAX_NAME_LENGTH {
            return Err(MqError::Setup(format!(
                "Routing key must be at most {MAX_NAME_LENGTH} bytes."
            )));
        }
        if routing_key.contains('\0') {
            return Err(MqError::Setup(
                "Routing key must not contain a NUL character.".to_owned(),
            ));
        }
        validate_arguments(&arguments, "binding", routing_key)?;
        let binding = MqBinding::new(
            queue.to_owned(),
            exchange.to_owned(),
            routing_key.to_owned(),
            arguments,
        );
        if self
            .bindings
            .iter()
            .any(|known| known.same_target(&binding))
        {
            return Err(MqError::Setup(format!(
                "Binding '{queue}' <- '{exchange}' ('{routing_key}') is already declared."
            )));
        }
        self.bindings.push(binding);
        Ok(self)
    }

    /// Найти очередь по имени, включая производные.
    pub fn find_queue(&self, name: &str) -> Option<&MqQueue> {
        self.queues.iter().find(|queue| queue.name() == name)
    }

    /// Exchange'и в порядке объявления.
    pub fn exchanges(&self) -> &[MqExchange] {
        &self.exchanges
    }

    /// Очереди в порядке объявления, включая производные.
    pub fn queues(&self) -> &[MqQueue] {
        &self.queues
    }

    /// Биндинги в порядке объявления.
    pub fn bindings(&self) -> &[MqBinding] {
        &self.bindings
    }

    /// Пуста ли топология.
    pub fn is_empty(&self) -> bool {
        self.exchanges.is_empty() && self.queues.is_empty() && self.bindings.is_empty()
    }

    /// Итоговая проверка: биндинг не ссылается на необъявленную очередь или exchange.
    ///
    /// # Ошибки
    ///
    /// [`MqError::Setup`] — перекрёстная ссылка нарушена.
    pub fn validate(&self) -> Result<(), MqError> {
        for binding in &self.bindings {
            if self.find_queue(binding.queue()).is_none()
                || self
                    .exchanges
                    .iter()
                    .all(|exchange| exchange.name() != binding.exchange())
            {
                return Err(MqError::Setup(format!(
                    "Binding '{}' <- '{}' refers to an undeclared queue or exchange.",
                    binding.queue(),
                    binding.exchange()
                )));
            }
        }
        Ok(())
    }
}

impl fmt::Display for MqSetup {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} exchange(s), {} queue(s), {} binding(s)",
            self.exchanges.len(),
            self.queues.len(),
            self.bindings.len()
        )
    }
}

fn validate_name(name: &str, what: &str) -> Result<(), MqError> {
    if name.trim().is_empty() {
        return Err(MqError::Setup(format!(
            "The {what} name must not be empty."
        )));
    }
    if name.len() > MAX_NAME_LENGTH {
        return Err(MqError::Setup(format!(
            "The {what} name '{name}' is longer than {MAX_NAME_LENGTH} bytes."
        )));
    }
    if name.contains('\0') {
        return Err(MqError::Setup(format!(
            "The {what} name must not contain a NUL character."
        )));
    }
    if name.starts_with(RESERVED_PREFIX) {
        return Err(MqError::Setup(format!(
            "The {what} name '{name}' uses the reserved prefix '{RESERVED_PREFIX}'."
        )));
    }
    Ok(())
}

fn validate_arguments(arguments: &MqArguments, what: &str, owner: &str) -> Result<(), MqError> {
    for (name, _) in arguments.iter() {
        if name.is_empty() {
            return Err(MqError::Setup(format!(
                "The {what} '{owner}' has an empty argument name."
            )));
        }
        if name.len() > MAX_NAME_LENGTH {
            return Err(MqError::Setup(format!(
                "The argument name of {what} '{owner}' is longer than {MAX_NAME_LENGTH} bytes."
            )));
        }
        if name.contains('\0') {
            return Err(MqError::Setup(format!(
                "The argument name of {what} '{owner}' must not contain a NUL character."
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::MqSetup;
    use crate::error::MqError;
    use crate::exchange::MqExchangeType;
    use crate::value::MqArguments;

    fn setup() -> MqSetup {
        MqSetup::new()
            .exchange("events", MqExchangeType::Topic)
            .expect("an exchange")
            .queue("notes", |queue| {
                queue.dead_letter().retry(Duration::from_secs(5))
            })
            .expect("a queue")
            .bind("notes", "events", "notes.created")
            .expect("a binding")
    }

    #[test]
    fn a_topology_holds_exchanges_queues_and_bindings() {
        let topology = setup();
        assert_eq!(topology.exchanges().len(), 1);
        assert_eq!(topology.queues().len(), 3);
        assert_eq!(topology.bindings().len(), 1);
        assert!(!topology.is_empty());
        assert!(topology.find_queue("notes").is_some());
        assert_eq!(
            topology.find_queue("notes.dlq").expect("a dlq").owner(),
            Some("notes")
        );
        assert_eq!(
            topology.find_queue("notes.retry").expect("a retry").owner(),
            Some("notes")
        );
        assert_eq!(
            topology.to_string(),
            "1 exchange(s), 3 queue(s), 1 binding(s)"
        );
        topology.validate().expect("a consistent topology");
    }

    #[test]
    fn an_empty_topology_is_valid() {
        let topology = MqSetup::new();
        assert!(topology.is_empty());
        topology.validate().expect("an empty topology");
    }

    #[test]
    fn names_follow_the_amqp_rules() {
        for name in ["", "  ", "amq.direct"] {
            assert!(
                MqSetup::new()
                    .exchange(name, MqExchangeType::Direct)
                    .is_err_and(|error| matches!(error, MqError::Setup(_))),
                "{name}"
            );
        }
        let long = "x".repeat(256);
        assert!(MqSetup::new().queue(&long, |queue| queue).is_err());
        let with_nul = "queue\0name";
        assert!(MqSetup::new().queue(with_nul, |queue| queue).is_err());
    }

    #[test]
    fn duplicates_are_rejected() {
        assert!(
            MqSetup::new()
                .exchange("events", MqExchangeType::Direct)
                .expect("the first exchange")
                .exchange("events", MqExchangeType::Direct)
                .is_err()
        );
        assert!(
            MqSetup::new()
                .queue("notes", |queue| queue)
                .expect("the first queue")
                .queue("notes", |queue| queue)
                .is_err()
        );
        let with_derived = MqSetup::new()
            .queue("notes", |queue| queue.dead_letter())
            .expect("a queue with a dlq");
        assert!(with_derived.queue("notes.dlq", |queue| queue).is_err());
        assert!(
            MqSetup::new()
                .queue("notes", |queue| queue)
                .expect("a queue")
                .queue("notes.dlq", |queue| queue)
                .expect("a standalone queue")
                .queue("notes", |queue| queue.dead_letter())
                .is_err()
        );
    }

    #[test]
    fn bindings_require_declared_ends_and_are_unique() {
        let topology = MqSetup::new()
            .exchange("events", MqExchangeType::Topic)
            .expect("an exchange")
            .queue("notes", |queue| queue)
            .expect("a queue");
        assert!(topology.clone().bind("other", "events", "key").is_err());
        assert!(topology.clone().bind("notes", "other", "key").is_err());
        assert!(topology.clone().bind("notes", "events", "").is_ok());
        let bound = topology
            .clone()
            .bind("notes", "events", "key")
            .expect("a binding");
        assert!(bound.clone().bind("notes", "events", "key").is_err());
        let long = "x".repeat(256);
        assert!(topology.clone().bind("notes", "events", &long).is_err());
    }

    #[test]
    fn binding_arguments_are_carried() {
        let arguments = MqArguments::new()
            .with("x-match", "all")
            .with("kind", "note");
        let topology = MqSetup::new()
            .exchange("events", MqExchangeType::Headers)
            .expect("an exchange")
            .queue("notes", |queue| queue)
            .expect("a queue")
            .bind_with_arguments("notes", "events", "", arguments.clone())
            .expect("a binding");
        assert_eq!(topology.bindings()[0].arguments(), &arguments);
    }
}
