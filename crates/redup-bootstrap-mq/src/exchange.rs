//! Описание exchange'а из топологии службы.

use crate::value::MqArguments;

/// Тип exchange'а RabbitMQ.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum MqExchangeType {
    /// Маршрутизация по точному совпадению routing key.
    #[default]
    Direct,
    /// Маршрутизация по шаблону routing key.
    Topic,
    /// Во все привязанные очереди; routing key игнорируется.
    Fanout,
    /// Маршрутизация по заголовкам сообщения.
    Headers,
}

impl MqExchangeType {
    /// Имя типа в AMQP.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Topic => "topic",
            Self::Fanout => "fanout",
            Self::Headers => "headers",
        }
    }
}

/// Exchange из [`crate::MqSetup`]. Всегда durable и не auto-delete.
#[derive(Debug, Clone)]
pub struct MqExchange {
    name: String,
    kind: MqExchangeType,
    arguments: MqArguments,
}

impl MqExchange {
    pub(crate) fn new(name: String, kind: MqExchangeType, arguments: MqArguments) -> Self {
        Self {
            name,
            kind,
            arguments,
        }
    }

    /// Имя.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Тип.
    pub fn kind(&self) -> MqExchangeType {
        self.kind
    }

    /// Аргументы объявления.
    pub fn arguments(&self) -> &MqArguments {
        &self.arguments
    }
}
