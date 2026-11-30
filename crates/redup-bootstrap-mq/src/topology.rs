//! Единственный путь применения топологии: объявление, проверка и ручная команда службы.

use lapin::types::LongString;
use lapin::{
    Channel, Connection, ConnectionProperties, ExchangeKind, options::ExchangeDeclareOptions,
    options::QueueBindOptions, options::QueueDeclareOptions,
};
use tokio_util::sync::CancellationToken;

use crate::config::MqConfig;
use crate::error::MqError;
use crate::exchange::MqExchangeType;
use crate::init::MqInit;
use crate::setup::MqSetup;

/// Применение топологии службы.
///
/// Это единственный путь применения: инициализация зависимости модуля и команда ручного
/// объявления топологии утилиты службы (например, `mq init`) вызывают одну и ту же функцию.
/// Инициализация модуля работает на его соединении; [`MqTopology::apply`] открывает отдельное
/// короткоживущее соединение без автоматического восстановления.
pub struct MqTopology;

impl MqTopology {
    /// Применить политику к топологии на отдельном соединении.
    ///
    /// # Ошибки
    ///
    /// [`MqError::Connect`] — соединение не установлено; [`MqError::Topology`] — объявление или
    /// проверка не прошли; [`MqError::Timeout`] — прогон не уложился в `mq.initTimeout`;
    /// [`MqError::Cancelled`] — прогон отменён.
    pub async fn apply(
        config: &MqConfig,
        setup: &MqSetup,
        policy: MqInit,
        token: &CancellationToken,
    ) -> Result<(), MqError> {
        if policy == MqInit::None {
            return Ok(());
        }
        let limit = config.init_timeout();
        let run = apply_own(config, setup, policy);
        tokio::select! {
            biased;
            _ = token.cancelled() => Err(MqError::Cancelled),
            result = tokio::time::timeout(limit, run) => match result {
                Ok(result) => result,
                Err(_) => Err(MqError::Timeout {
                    operation: "topology application",
                    limit,
                }),
            },
        }
    }

    /// Применить политику к топологии на готовом канале.
    ///
    /// # Ошибки
    ///
    /// [`MqError::Topology`] — объявление или проверка не прошли.
    pub(crate) async fn apply_on(
        channel: &Channel,
        setup: &MqSetup,
        policy: MqInit,
    ) -> Result<(), MqError> {
        setup.validate()?;
        match policy {
            MqInit::None => Ok(()),
            MqInit::Declare => declare(channel, setup).await,
            MqInit::Verify => verify(channel, setup).await,
        }
    }
}

/// Короткоживущее соединение для ручного применения топологии.
async fn apply_own(config: &MqConfig, setup: &MqSetup, policy: MqInit) -> Result<(), MqError> {
    let properties = ConnectionProperties::default()
        .with_connection_name(LongString::from(b"redup-bootstrap-topology".to_vec()));
    let uri = config.uri();
    let connect = Connection::connect(&uri, properties);
    let connection = match tokio::time::timeout(config.connect_timeout(), connect).await {
        Ok(Ok(connection)) => connection,
        Ok(Err(error)) => return Err(MqError::Connect(error)),
        Err(_) => {
            return Err(MqError::Timeout {
                operation: "RabbitMQ connection",
                limit: config.connect_timeout(),
            });
        }
    };
    let channel = connection
        .create_channel()
        .await
        .map_err(MqError::Topology)?;
    let result = MqTopology::apply_on(&channel, setup, policy).await;
    let _ = channel.close(200, "topology applied".into()).await;
    let _ = connection.close(200, "topology applied".into()).await;
    result
}

/// Объявить exchange'и, очереди и биндинги; повторное объявление идемпотентно.
async fn declare(channel: &Channel, setup: &MqSetup) -> Result<(), MqError> {
    let exchange_options = ExchangeDeclareOptions {
        durable: true,
        ..ExchangeDeclareOptions::default()
    };
    for exchange in setup.exchanges() {
        channel
            .exchange_declare(
                exchange.name().into(),
                exchange_kind(exchange.kind()),
                exchange_options,
                exchange.arguments().to_field_table(),
            )
            .await
            .map_err(MqError::Topology)?;
    }
    let queue_options = QueueDeclareOptions {
        durable: true,
        ..QueueDeclareOptions::default()
    };
    for queue in setup.queues() {
        channel
            .queue_declare(
                queue.name().into(),
                queue_options,
                queue.arguments().to_field_table(),
            )
            .await
            .map_err(MqError::Topology)?;
    }
    for binding in setup.bindings() {
        channel
            .queue_bind(
                binding.queue().into(),
                binding.exchange().into(),
                binding.routing_key().into(),
                QueueBindOptions::default(),
                binding.arguments().to_field_table(),
            )
            .await
            .map_err(MqError::Topology)?;
    }
    tracing::info!(topology = %setup, "message topology is declared");
    Ok(())
}

/// Проверить существование exchange'ей и очередей пассивным объявлением.
async fn verify(channel: &Channel, setup: &MqSetup) -> Result<(), MqError> {
    let exchange_options = ExchangeDeclareOptions {
        passive: true,
        ..ExchangeDeclareOptions::default()
    };
    for exchange in setup.exchanges() {
        channel
            .exchange_declare(
                exchange.name().into(),
                exchange_kind(exchange.kind()),
                exchange_options,
                exchange.arguments().to_field_table(),
            )
            .await
            .map_err(MqError::Topology)?;
    }
    let queue_options = QueueDeclareOptions {
        passive: true,
        ..QueueDeclareOptions::default()
    };
    for queue in setup.queues() {
        channel
            .queue_declare(queue.name().into(), queue_options, Default::default())
            .await
            .map_err(MqError::Topology)?;
    }
    tracing::info!(
        topology = %setup,
        "message topology is verified (bindings are not verifiable over AMQP)"
    );
    Ok(())
}

fn exchange_kind(kind: MqExchangeType) -> ExchangeKind {
    match kind {
        MqExchangeType::Direct => ExchangeKind::Direct,
        MqExchangeType::Topic => ExchangeKind::Topic,
        MqExchangeType::Fanout => ExchangeKind::Fanout,
        MqExchangeType::Headers => ExchangeKind::Headers,
    }
}
