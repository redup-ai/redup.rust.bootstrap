//! Ошибки настройки, публикации и работы с брокером.

use std::fmt;
use std::time::Duration;

use redup_bootstrap::MetricError;

/// Причина отказа публикации.
///
/// Отказ — исключение, а не статус: при включённых подтверждениях неудача публикации означает,
/// что сообщение не принято брокером, и вызывающий обязан её обработать.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MqPublishFailure {
    /// Брокер вернул сообщение: под routing key нет очереди — ошибка топологии.
    Unrouted,
    /// Брокер не смог сохранить сообщение.
    Nacked,
    /// Истёк `mq.publishTimeout`: брокер держит соединение в blocked, соединение
    /// восстанавливается или ещё не открыто. Брошенная публикация может дойти позже.
    Timeout,
}

impl fmt::Display for MqPublishFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Unrouted => "unrouted",
            Self::Nacked => "nacked",
            Self::Timeout => "timeout",
        })
    }
}

/// Отказ публикации сexchange'ом, routing key и причиной.
#[derive(Debug)]
pub struct MqPublishError {
    failure: MqPublishFailure,
    exchange: String,
    routing_key: String,
    message: String,
    source: Option<Box<dyn std::error::Error + Send + Sync>>,
}

impl MqPublishError {
    /// Причина отказа.
    pub fn failure(&self) -> MqPublishFailure {
        self.failure
    }

    /// Exchange публикации; пустая строка — default exchange.
    pub fn exchange(&self) -> &str {
        &self.exchange
    }

    /// Routing key публикации.
    pub fn routing_key(&self) -> &str {
        &self.routing_key
    }

    pub(crate) fn new(
        failure: MqPublishFailure,
        exchange: impl Into<String>,
        routing_key: impl Into<String>,
        message: impl Into<String>,
        source: Option<Box<dyn std::error::Error + Send + Sync>>,
    ) -> Self {
        Self {
            failure,
            exchange: exchange.into(),
            routing_key: routing_key.into(),
            message: message.into(),
            source,
        }
    }
}

impl fmt::Display for MqPublishError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let exchange = if self.exchange.is_empty() {
            "(default)"
        } else {
            self.exchange.as_str()
        };
        write!(
            formatter,
            "publish to exchange '{exchange}' with routing key '{}' failed ({}): {}",
            self.routing_key, self.failure, self.message
        )
    }
}

impl std::error::Error for MqPublishError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source
            .as_ref()
            .map(|source| source.as_ref() as &(dyn std::error::Error + 'static))
    }
}

/// Ошибка настройки RabbitMQ, топологии, подключения или кодека сообщения.
#[derive(Debug)]
pub enum MqError {
    /// Описание топологии нарушает правила пакета.
    Setup(String),
    /// Аргумент операции недопустим.
    Invalid(String),
    /// Соединение с брокером не установлено.
    Connect(lapin::Error),
    /// Топология не объявлена или не проверена.
    Topology(lapin::Error),
    /// Публикация не выполнена.
    Publish(MqPublishError),
    /// Сообщение не сериализовано.
    Serialize {
        /// Content type сообщения.
        content_type: String,
        /// Причина отказа.
        message: String,
    },
    /// Тело сообщения не разобрано.
    Deserialize {
        /// Content type сообщения.
        content_type: String,
        /// Причина отказа.
        message: String,
    },
    /// Операция не уложилась в предел времени.
    Timeout {
        /// Что именно не успело.
        operation: &'static str,
        /// Предел.
        limit: Duration,
    },
    /// Операция отменена вызывающей стороной.
    Cancelled,
    /// Модуль уже остановлен.
    Closed,
    /// Сосед временно недоступен; вызывающий может повторить.
    NotReady(String),
    /// Потребитель для очереди уже зарегистрирован или настройки недопустимы.
    Consume(String),
    /// Инструменты метрик не созданы: нарушены правила имён.
    Metrics(MetricError),
}

impl fmt::Display for MqError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Setup(message) => write!(formatter, "the message topology is invalid: {message}"),
            Self::Invalid(message) => {
                write!(formatter, "the RabbitMQ operation is invalid: {message}")
            }
            Self::Connect(error) => write!(formatter, "the RabbitMQ connection failed: {error}"),
            Self::Topology(error) => {
                write!(formatter, "the message topology is not applied: {error}")
            }
            Self::Publish(error) => error.fmt(formatter),
            Self::Serialize {
                content_type,
                message,
            } => write!(
                formatter,
                "the message is not serialized as '{content_type}': {message}"
            ),
            Self::Deserialize {
                content_type,
                message,
            } => write!(
                formatter,
                "the message is not deserialized as '{content_type}': {message}"
            ),
            Self::Timeout { operation, limit } => {
                write!(formatter, "the {operation} exceeded {limit:?}")
            }
            Self::Cancelled => formatter.write_str("the RabbitMQ operation is cancelled"),
            Self::Closed => formatter.write_str("the RabbitMQ module is closed"),
            Self::NotReady(message) => formatter.write_str(message),
            Self::Consume(message) => {
                write!(formatter, "the consumer is not registered: {message}")
            }
            Self::Metrics(error) => {
                write!(formatter, "the RabbitMQ metrics are not created: {error}")
            }
        }
    }
}

impl std::error::Error for MqError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Connect(error) | Self::Topology(error) => Some(error),
            Self::Publish(error) => Some(error),
            Self::Metrics(error) => Some(error),
            Self::Setup(_)
            | Self::Invalid(_)
            | Self::Serialize { .. }
            | Self::Deserialize { .. }
            | Self::Timeout { .. }
            | Self::Cancelled
            | Self::Closed
            | Self::NotReady(_)
            | Self::Consume(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{MqError, MqPublishError, MqPublishFailure};

    #[test]
    fn a_publish_error_names_the_target_and_reason() {
        let error = MqPublishError::new(
            MqPublishFailure::Unrouted,
            "events",
            "notes.created",
            "returned by the broker",
            None,
        );
        let text = error.to_string();
        assert!(text.contains("exchange 'events'"), "{text}");
        assert!(text.contains("routing key 'notes.created'"), "{text}");
        assert!(text.contains("unrouted"), "{text}");
        assert_eq!(error.failure(), MqPublishFailure::Unrouted);
    }

    #[test]
    fn a_default_exchange_is_named_in_messages() {
        let error = MqPublishError::new(
            MqPublishFailure::Nacked,
            "",
            "queue",
            "nacked by the broker",
            None,
        );
        assert!(error.to_string().contains("(default)"));
    }

    #[test]
    fn timeout_messages_name_the_operation() {
        assert_eq!(
            MqError::Timeout {
                operation: "publication",
                limit: Duration::from_secs(3),
            }
            .to_string(),
            "the publication exceeded 3s"
        );
    }
}
