//! Биндинг очереди к exchange'у.

use crate::value::MqArguments;

/// Биндинг очереди к exchange'у из [`crate::MqSetup`].
#[derive(Debug, Clone)]
pub struct MqBinding {
    queue: String,
    exchange: String,
    routing_key: String,
    arguments: MqArguments,
}

impl MqBinding {
    pub(crate) fn new(
        queue: String,
        exchange: String,
        routing_key: String,
        arguments: MqArguments,
    ) -> Self {
        Self {
            queue,
            exchange,
            routing_key,
            arguments,
        }
    }

    /// Очередь.
    pub fn queue(&self) -> &str {
        &self.queue
    }

    /// Exchange.
    pub fn exchange(&self) -> &str {
        &self.exchange
    }

    /// Routing key; для topic — шаблон.
    pub fn routing_key(&self) -> &str {
        &self.routing_key
    }

    /// Аргументы биндинга, например для headers-exchange.
    pub fn arguments(&self) -> &MqArguments {
        &self.arguments
    }

    /// Тот же биндинг по очереди, exchange'у и routing key.
    pub(crate) fn same_target(&self, other: &Self) -> bool {
        self.queue == other.queue
            && self.exchange == other.exchange
            && self.routing_key == other.routing_key
    }
}
