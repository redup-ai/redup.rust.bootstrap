//! Описание очереди из топологии службы и её построитель.

use std::time::Duration;

use crate::value::{MqArguments, MqValue};

/// Роль очереди в топологии.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MqQueueKind {
    /// Основная очередь службы.
    Main,
    /// Dead-letter-очередь `{queue}.dlq` — место отравленных сообщений.
    DeadLetter,
    /// Retry-очередь `{queue}.retry` с задержкой и возвратом в основную.
    Retry,
}

impl MqQueueKind {
    /// Имя роли для журнала и сведений.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::DeadLetter => "dead-letter",
            Self::Retry => "retry",
        }
    }
}

/// Очередь из [`crate::MqSetup`]. Всегда durable, не exclusive и не auto-delete.
#[derive(Debug, Clone)]
pub struct MqQueue {
    name: String,
    kind: MqQueueKind,
    owner: Option<String>,
    arguments: MqArguments,
    dead_letter_queue: Option<String>,
    no_dead_letter: bool,
    retry_queue: Option<String>,
    retry_delay: Option<Duration>,
    consumer_timeout: Option<Duration>,
}

impl MqQueue {
    /// Имя.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Роль.
    pub fn kind(&self) -> MqQueueKind {
        self.kind
    }

    /// Для производной очереди — имя основной; у основной — `None`.
    pub fn owner(&self) -> Option<&str> {
        self.owner.as_deref()
    }

    /// Аргументы объявления.
    pub fn arguments(&self) -> &MqArguments {
        &self.arguments
    }

    /// Имя dead-letter-очереди, если объявлена.
    pub fn dead_letter_queue(&self) -> Option<&str> {
        self.dead_letter_queue.as_deref()
    }

    /// Dead-letter-очередь осознанно не заведена: потери при отказе приняты.
    pub fn no_dead_letter(&self) -> bool {
        self.no_dead_letter
    }

    /// Имя retry-очереди, если объявлена.
    pub fn retry_queue(&self) -> Option<&str> {
        self.retry_queue.as_deref()
    }

    /// Задержка повтора, если retry-очередь объявлена.
    pub fn retry_delay(&self) -> Option<Duration> {
        self.retry_delay
    }

    /// `x-consumer-timeout` очереди, если задан.
    pub fn consumer_timeout(&self) -> Option<Duration> {
        self.consumer_timeout
    }
}

/// Построитель очереди в [`crate::MqSetup::queue`].
///
/// Имена производных очередей фиксированы: `{queue}.dlq` и `{queue}.retry`. Нарушения проверяются
/// при завершении настройки, и [`crate::MqSetup::queue`] возвращает ошибку до старта службы.
#[derive(Debug, Clone)]
pub struct MqQueueBuilder {
    name: String,
    arguments: MqArguments,
    dead_letter_queue: Option<String>,
    no_dead_letter: bool,
    retry_queue: Option<String>,
    retry_delay: Option<Duration>,
    consumer_timeout: Option<Duration>,
    problems: Vec<String>,
}

impl MqQueueBuilder {
    pub(crate) fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            arguments: MqArguments::new(),
            dead_letter_queue: None,
            no_dead_letter: false,
            retry_queue: None,
            retry_delay: None,
            consumer_timeout: None,
            problems: Vec::new(),
        }
    }

    /// Приоритетная очередь: `x-max-priority` (1..255, classic-очереди).
    pub fn max_priority(mut self, max_priority: u8) -> Self {
        if max_priority == 0 {
            self.problems
                .push("x-max-priority must be in range 1..255.".to_owned());
        }
        self.set_argument("x-max-priority", i64::from(max_priority))
    }

    /// `x-consumer-timeout`: предел на подтверждение доставки, после которого брокер закрывает
    /// канал потребителя. Только для quorum-очередей: classic-очереди RabbitMQ 4.x отвергают
    /// аргумент.
    pub fn consumer_timeout(mut self, timeout: Duration) -> Self {
        if timeout.is_zero() {
            self.problems
                .push("Consumer timeout must be positive.".to_owned());
        }
        self.consumer_timeout = Some(timeout);
        self.set_argument("x-consumer-timeout", millis(timeout))
    }

    /// Dead-letter-очередь `{queue}.dlq` через default exchange.
    pub fn dead_letter(mut self) -> Self {
        if self.dead_letter_queue.is_some() {
            self.problems.push(format!(
                "Dead-letter queue is already declared for '{}'.",
                self.name
            ));
            return self;
        }
        if self.no_dead_letter {
            self.problems.push(format!(
                "Queue '{}' is declared without a dead-letter queue: dead_letter() contradicts it.",
                self.name
            ));
            return self;
        }
        let dead_letter = format!("{}.dlq", self.name);
        self.dead_letter_queue = Some(dead_letter.clone());
        self.set_argument("x-dead-letter-exchange", "")
            .set_argument("x-dead-letter-routing-key", dead_letter)
    }

    /// Осознанный отказ от dead-letter-очереди: отвергнутые сообщения теряются.
    pub fn no_dead_letter(mut self) -> Self {
        if self.dead_letter_queue.is_some() {
            self.problems.push(format!(
                "Queue '{}' already has a dead-letter queue: no_dead_letter() contradicts it.",
                self.name
            ));
            return self;
        }
        self.no_dead_letter = true;
        self
    }

    /// Retry-очередь `{queue}.retry`: сообщение живёт в ней `delay` и возвращается в основную.
    ///
    /// У очереди ровно одна задержка: TTL истекает только у головы очереди, и разные задержки
    /// блокировали бы друг друга.
    pub fn retry(mut self, delay: Duration) -> Self {
        if delay.is_zero() {
            self.problems
                .push("Retry delay must be positive.".to_owned());
            return self;
        }
        if self.retry_queue.is_some() {
            self.problems.push(format!(
                "Retry queue is already declared for '{}': a queue has exactly one retry delay.",
                self.name
            ));
            return self;
        }
        let retry = format!("{}.retry", self.name);
        self.retry_queue = Some(retry);
        self.retry_delay = Some(delay);
        self
    }

    /// Произвольный аргумент объявления очереди. Повторное имя — ошибка.
    pub fn argument(self, name: impl Into<String>, value: impl Into<MqValue>) -> Self {
        self.set_argument(name, value)
    }

    fn set_argument(mut self, name: impl Into<String>, value: impl Into<MqValue>) -> Self {
        let name = name.into();
        if self.arguments.get(&name).is_some() {
            self.problems.push(format!(
                "Argument '{name}' is already set for queue '{}'.",
                self.name
            ));
            return self;
        }
        self.arguments.insert(name, value);
        self
    }

    /// Завершить настройку: основная очередь и её производные.
    pub(crate) fn complete(self) -> Result<(MqQueue, Vec<MqQueue>), String> {
        if !self.problems.is_empty() {
            return Err(self.problems.join(" "));
        }
        if self.consumer_timeout.is_some() {
            let quorum = self
                .arguments
                .get("x-queue-type")
                .and_then(MqValue::as_string)
                .is_some_and(|kind| kind == "quorum");
            if !quorum {
                return Err(format!(
                    "ConsumerTimeout on queue '{}' requires a quorum queue \
                     (argument \"x-queue-type\", \"quorum\"): classic queues reject \
                     x-consumer-timeout in RabbitMQ 4.x.",
                    self.name
                ));
            }
        }

        let main = MqQueue {
            name: self.name.clone(),
            kind: MqQueueKind::Main,
            owner: None,
            arguments: self.arguments,
            dead_letter_queue: self.dead_letter_queue.clone(),
            no_dead_letter: self.no_dead_letter,
            retry_queue: self.retry_queue.clone(),
            retry_delay: self.retry_delay,
            consumer_timeout: self.consumer_timeout,
        };
        let mut derived = Vec::new();
        if let Some(name) = &self.dead_letter_queue {
            derived.push(MqQueue {
                name: name.clone(),
                kind: MqQueueKind::DeadLetter,
                owner: Some(self.name.clone()),
                arguments: MqArguments::new(),
                dead_letter_queue: None,
                no_dead_letter: false,
                retry_queue: None,
                retry_delay: None,
                consumer_timeout: None,
            });
        }
        if let Some(name) = &self.retry_queue {
            let arguments = MqArguments::new()
                .with(
                    "x-message-ttl",
                    millis(self.retry_delay.unwrap_or_default()),
                )
                .with("x-dead-letter-exchange", "")
                .with("x-dead-letter-routing-key", self.name.clone());
            derived.push(MqQueue {
                name: name.clone(),
                kind: MqQueueKind::Retry,
                owner: Some(self.name.clone()),
                arguments,
                dead_letter_queue: None,
                no_dead_letter: false,
                retry_queue: None,
                retry_delay: None,
                consumer_timeout: None,
            });
        }
        Ok((main, derived))
    }
}

fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{MqQueueBuilder, MqQueueKind};

    #[test]
    fn a_plain_queue_has_no_derivatives() {
        let (main, derived) = MqQueueBuilder::new("notes")
            .complete()
            .expect("a valid queue");
        assert_eq!(main.kind(), MqQueueKind::Main);
        assert_eq!(main.owner(), None);
        assert_eq!(main.dead_letter_queue(), None);
        assert_eq!(main.retry_queue(), None);
        assert!(derived.is_empty());
    }

    #[test]
    fn dead_letter_and_retry_produce_derived_queues() {
        let (main, derived) = MqQueueBuilder::new("notes")
            .dead_letter()
            .retry(Duration::from_millis(1500))
            .complete()
            .expect("a valid queue");
        assert_eq!(main.dead_letter_queue(), Some("notes.dlq"));
        assert_eq!(main.retry_queue(), Some("notes.retry"));
        assert_eq!(main.retry_delay(), Some(Duration::from_millis(1500)));
        assert_eq!(
            main.arguments().get("x-dead-letter-routing-key"),
            Some(&crate::MqValue::String("notes.dlq".to_owned()))
        );
        assert_eq!(derived.len(), 2);
        assert_eq!(derived[0].kind(), MqQueueKind::DeadLetter);
        assert_eq!(derived[0].name(), "notes.dlq");
        assert_eq!(derived[0].owner(), Some("notes"));
        assert_eq!(derived[1].kind(), MqQueueKind::Retry);
        assert_eq!(derived[1].name(), "notes.retry");
        assert_eq!(
            derived[1].arguments().get("x-message-ttl"),
            Some(&crate::MqValue::I64(1500))
        );
        assert_eq!(
            derived[1].arguments().get("x-dead-letter-routing-key"),
            Some(&crate::MqValue::String("notes".to_owned()))
        );
    }

    #[test]
    fn contradictions_are_rejected() {
        let error = MqQueueBuilder::new("notes")
            .dead_letter()
            .dead_letter()
            .complete()
            .expect_err("a duplicate dead-letter queue");
        assert!(error.contains("already declared"), "{error}");

        let error = MqQueueBuilder::new("notes")
            .dead_letter()
            .no_dead_letter()
            .complete()
            .expect_err("contradictory declarations");
        assert!(error.contains("contradicts"), "{error}");

        let error = MqQueueBuilder::new("notes")
            .retry(Duration::from_secs(1))
            .retry(Duration::from_secs(2))
            .complete()
            .expect_err("a duplicate retry queue");
        assert!(error.contains("exactly one retry delay"), "{error}");
    }

    #[test]
    fn a_duplicate_argument_is_rejected() {
        let error = MqQueueBuilder::new("notes")
            .argument("x-max-length", 10i64)
            .argument("x-max-length", 20i64)
            .complete()
            .expect_err("a duplicate argument");
        assert!(error.contains("already set"), "{error}");
    }

    #[test]
    fn consumer_timeout_requires_a_quorum_queue() {
        let error = MqQueueBuilder::new("notes")
            .consumer_timeout(Duration::from_secs(1))
            .complete()
            .expect_err("a classic queue");
        assert!(error.contains("quorum"), "{error}");

        let (main, _) = MqQueueBuilder::new("notes")
            .argument("x-queue-type", "quorum")
            .consumer_timeout(Duration::from_secs(1))
            .complete()
            .expect("a quorum queue");
        assert_eq!(main.consumer_timeout(), Some(Duration::from_secs(1)));
    }

    #[test]
    fn priority_is_bounded() {
        assert!(
            MqQueueBuilder::new("notes")
                .max_priority(0)
                .complete()
                .is_err()
        );
        assert!(
            MqQueueBuilder::new("notes")
                .max_priority(255)
                .complete()
                .is_ok()
        );
    }
}
