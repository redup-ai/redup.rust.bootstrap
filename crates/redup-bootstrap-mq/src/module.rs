//! Модуль RabbitMQ: соединение, зависимость `rabbitmq:{vhost}`, потребители и публикаторы.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use redup_bootstrap::{
    Context, Dependency, DependencyRole, Health, Init, Module, ModuleError, Phase, WatchMode,
    async_trait,
};
use tokio_util::sync::CancellationToken;

use crate::config::MqConfig;
use crate::connection::ConnectionManager;
use crate::consumer::{Handler, MqConsumeOptions, MqConsumer};
use crate::delivery::{MqDelivery, MqOutcome};
use crate::error::MqError;
use crate::init::MqInit;
use crate::metrics::MqMetrics;
use crate::probe::MqProbe;
use crate::publisher::{MqPublishOptions, MqPublisher};
use crate::serialize::{JsonSerializer, MqSerializer};
use crate::setup::MqSetup;
use crate::shared::MqShared;
use crate::topology::MqTopology;

/// Шаг ожидания остановки потребителей при дренаже.
const DRAIN_STEP: Duration = Duration::from_millis(50);

/// RabbitMQ как зависимость службы.
///
/// Модуль владеет одним соединением и зависимостью `rabbitmq:{vhost}`. Прикладной модуль получает
/// ссылку на него аргументом сборки, отслеживает зависимость как критическую, регистрирует
/// потребителей и публикаторов:
///
/// ```
/// # use redup_bootstrap_mq::{MqModule, MqOutcome};
/// # async fn assemble(link: redup_bootstrap::Link<MqModule>) -> Result<(), Box<dyn std::error::Error>> {
/// let Some(mq) = link.get() else { return Ok(()) };
/// let _dependency = mq.dependency();
/// let publisher = mq.publisher("events", Default::default())?;
/// let _consumer = mq.consume("events", Default::default(), |_delivery, _token| async {
///     MqOutcome::Ack
/// })?;
/// # Ok(())
/// # }
/// ```
pub struct MqModule {
    shared: Arc<MqShared>,
    consumers: Mutex<BTreeMap<String, Arc<MqConsumer>>>,
    publishers: Mutex<Vec<Arc<MqPublisher>>>,
    dependency: Dependency,
    health: Health,
    config: Arc<MqConfig>,
    setup: Arc<MqSetup>,
}

#[async_trait]
impl Module for MqModule {
    const NAME: &'static str = "Mq";
    type Config = MqConfig;
    type Args = MqSetup;

    async fn create(
        config: MqConfig,
        setup: MqSetup,
        ctx: &mut Context<'_>,
    ) -> Result<Self, ModuleError> {
        setup
            .validate()
            .map_err(|error| -> ModuleError { Box::new(error) })?;
        let config = Arc::new(config);
        let setup = Arc::new(setup);
        let health = ctx.health();
        let load = ctx.load();
        let token = ctx.token();
        let metrics = Arc::new(
            MqMetrics::new(ctx.meter())
                .map_err(|error| -> ModuleError { Box::new(MqError::Metrics(error)) })?,
        );
        let connection_name = config.resolved_connection_name(ctx.service().name());
        let connection = ConnectionManager::new(
            Arc::clone(&config),
            connection_name.clone(),
            Arc::clone(&metrics),
            health.clone(),
            token.clone(),
        );
        let drain = CancellationToken::new();
        let shared = MqShared::new(
            Arc::clone(&config),
            Arc::clone(&setup),
            Arc::clone(&connection),
            Arc::clone(&metrics),
            health.clone(),
            load,
            token.clone(),
            drain,
        );

        warn_about_modes(&config);

        let name = config.dependency_name();
        let probe = MqProbe::new(Arc::clone(&connection), metrics.probe_failures.clone());
        let mut builder = ctx.dependency(&name).probe(probe);
        if let Some(mode) = config.watch() {
            builder = builder.mode(mode);
        }
        if config.init() != MqInit::None {
            let shared = Arc::clone(&shared);
            let init_config = Arc::clone(&config);
            let init_setup = Arc::clone(&setup);
            builder = builder.init(Init::once(move || {
                let shared = Arc::clone(&shared);
                let config = Arc::clone(&init_config);
                let setup = Arc::clone(&init_setup);
                async move { initialize(shared, config, setup).await }
            }));
        }
        let dependency = builder
            .start()
            .map_err(|error| -> ModuleError { Box::new(error) })?;
        shared.set_dependency(dependency.clone());

        health.track(&dependency, DependencyRole::Critical);
        health.set(Phase::Serving);

        tracing::info!(
            connection = config.describe(),
            name = connection_name,
            init = config.init().as_str(),
            watch = ?config.watch(),
            topology = %setup,
            "RabbitMQ dependency is configured"
        );

        Ok(Self {
            shared,
            consumers: Mutex::new(BTreeMap::new()),
            publishers: Mutex::new(Vec::new()),
            dependency,
            health,
            config,
            setup,
        })
    }

    async fn start(&self) -> Result<(), ModuleError> {
        for consumer in lock(&self.consumers).values() {
            consumer.start();
        }
        Ok(())
    }

    async fn drain(&self) -> Result<(), ModuleError> {
        self.health.set(Phase::NotServing);
        self.shared.drain.cancel();
        loop {
            let finished = lock(&self.consumers)
                .values()
                .all(|consumer| is_finished(consumer));
            if finished {
                return Ok(());
            }
            tokio::select! {
                biased;
                _ = self.shared.token.cancelled() => return Ok(()),
                _ = tokio::time::sleep(DRAIN_STEP) => {}
            }
        }
    }

    async fn stop(&self) -> Result<(), ModuleError> {
        self.health.set(Phase::NotServing);
        self.shared.mark_closed();
        self.shared.drain.cancel();
        let consumers: Vec<_> = lock(&self.consumers).values().cloned().collect();
        for consumer in consumers {
            consumer.shutdown().await;
        }
        let publishers = lock(&self.publishers).clone();
        for publisher in publishers {
            publisher.close().await;
        }
        self.shared.connection.close().await;
        Ok(())
    }

    fn details(&self) -> Vec<(String, String)> {
        let mut details = vec![
            ("connection".to_owned(), self.shared.connection.describe()),
            (
                "connectionName".to_owned(),
                self.shared.connection.connection_name().to_owned(),
            ),
            ("init".to_owned(), self.config.init().as_str().to_owned()),
            (
                "watch".to_owned(),
                self.config
                    .watch()
                    .map_or_else(|| "inherited".to_owned(), watch_name),
            ),
            ("topology".to_owned(), self.setup.to_string()),
        ];
        for consumer in lock(&self.consumers).values() {
            details.push((
                format!("consumer {}", consumer.queue()),
                consumer.describe(),
            ));
        }
        let publishers = lock(&self.publishers).clone();
        let mut groups: BTreeMap<&str, Vec<&Arc<MqPublisher>>> = BTreeMap::new();
        for publisher in &publishers {
            groups
                .entry(publisher.exchange())
                .or_default()
                .push(publisher);
        }
        for (exchange, publishers) in groups {
            let name = if exchange.is_empty() {
                "(default)"
            } else {
                exchange
            };
            for (index, publisher) in publishers.iter().enumerate() {
                let key = if publishers.len() == 1 {
                    format!("publisher {name}")
                } else {
                    format!("publisher {name} #{}", index + 1)
                };
                details.push((key, publisher.describe()));
            }
        }
        details
    }
}

impl MqModule {
    /// Зависимость `rabbitmq:{vhost}`: её отслеживает здоровье прикладного модуля.
    pub fn dependency(&self) -> &Dependency {
        &self.dependency
    }

    /// Virtual host соединения.
    pub fn virtual_host(&self) -> &str {
        self.config.virtual_host()
    }

    /// Имя соединения в management UI.
    pub fn connection_name(&self) -> &str {
        self.shared.connection.connection_name()
    }

    /// Настройки подключения.
    pub fn config(&self) -> &MqConfig {
        &self.config
    }

    /// Описание топологии службы.
    pub fn setup(&self) -> &MqSetup {
        &self.setup
    }

    /// Зарегистрировать потребителя очереди с байтовым обработчиком.
    ///
    /// Потребление начинается [`redup_bootstrap::Module::start`] модуля. Повторная регистрация
    /// на ту же очередь — ошибка.
    ///
    /// # Ошибки
    ///
    /// [`MqError::Consume`] — настройки недопустимы или очередь уже занята; [`MqError::Closed`] —
    /// модуль остановлен.
    pub fn consume<F, Fut>(
        &self,
        queue: &str,
        options: MqConsumeOptions,
        handler: F,
    ) -> Result<MqConsumer, MqError>
    where
        F: Fn(MqDelivery, CancellationToken) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = MqOutcome> + Send + 'static,
    {
        if self.shared.is_closed() {
            return Err(MqError::Closed);
        }
        if queue.trim().is_empty() {
            return Err(MqError::Consume(
                "the queue name must not be empty".to_owned(),
            ));
        }
        let mut consumers = lock(&self.consumers);
        if consumers.contains_key(queue) {
            return Err(MqError::Consume(format!(
                "a consumer for queue '{queue}' is already registered"
            )));
        }
        let handler: Handler = Arc::new(move |delivery, token| Box::pin(handler(delivery, token)));
        let consumer =
            MqConsumer::new(Arc::clone(&self.shared), queue.to_owned(), options, handler)?;
        consumers.insert(queue.to_owned(), Arc::new(consumer.clone()));
        Ok(consumer)
    }

    /// Зарегистрировать потребителя с типизированным обработчиком.
    ///
    /// Тело разбирается до вызова обработчика; ошибка разбора — [`MqOutcome::Reject`] без вызова
    /// обработчика.
    ///
    /// # Ошибки
    ///
    /// Как у [`MqModule::consume`].
    pub fn consume_with<T, S, F, Fut>(
        &self,
        queue: &str,
        options: MqConsumeOptions,
        serializer: S,
        handler: F,
    ) -> Result<MqConsumer, MqError>
    where
        T: Send + 'static,
        S: MqSerializer<T> + 'static,
        F: Fn(MqDelivery, T, CancellationToken) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = MqOutcome> + Send + 'static,
    {
        let serializer = Arc::new(serializer);
        let handler = Arc::new(handler);
        let queue_name = queue.to_owned();
        self.consume(queue, options, move |delivery, token| {
            let serializer = Arc::clone(&serializer);
            let handler = Arc::clone(&handler);
            let queue_name = queue_name.clone();
            async move {
                match serializer.deserialize(delivery.body()) {
                    Ok(value) => handler(delivery, value, token).await,
                    Err(error) => {
                        tracing::warn!(
                            queue = %queue_name,
                            message = delivery.message_id().unwrap_or_default(),
                            error = %error,
                            "the message can not be deserialized: rejecting"
                        );
                        MqOutcome::Reject
                    }
                }
            }
        })
    }

    /// Зарегистрировать потребителя с JSON-обработчиком.
    ///
    /// # Ошибки
    ///
    /// Как у [`MqModule::consume`].
    pub fn consume_json<T, F, Fut>(
        &self,
        queue: &str,
        options: MqConsumeOptions,
        handler: F,
    ) -> Result<MqConsumer, MqError>
    where
        T: serde::Serialize + serde::de::DeserializeOwned + Send + Sync + 'static,
        F: Fn(MqDelivery, T, CancellationToken) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = MqOutcome> + Send + 'static,
    {
        self.consume_with(queue, options, JsonSerializer::new(), handler)
    }

    /// Создать публикатора в exchange; пустая строка — default exchange.
    ///
    /// # Ошибки
    ///
    /// [`MqError::Closed`] — модуль остановлен.
    pub fn publisher(
        &self,
        exchange: &str,
        options: MqPublishOptions,
    ) -> Result<MqPublisher, MqError> {
        if self.shared.is_closed() {
            return Err(MqError::Closed);
        }
        let publisher = MqPublisher::new(Arc::clone(&self.shared), exchange.to_owned(), options);
        lock(&self.publishers).push(Arc::new(publisher.clone()));
        Ok(publisher)
    }
}

/// Применить топологию на соединении модуля в пределах `mq.initTimeout`.
async fn initialize(
    shared: Arc<MqShared>,
    config: Arc<MqConfig>,
    setup: Arc<MqSetup>,
) -> Result<(), ModuleError> {
    let started = Instant::now();
    let limit = config.init_timeout();
    let run = async {
        let connection = shared.connection.ensure_open().await?;
        let channel = connection
            .create_channel()
            .await
            .map_err(MqError::Connect)?;
        let result = MqTopology::apply_on(&channel, &setup, config.init()).await;
        let _ = channel.close(200, "topology applied".into()).await;
        result
    };
    let result = tokio::select! {
        biased;
        _ = shared.token.cancelled() => Err(MqError::Cancelled),
        result = tokio::time::timeout(limit, run) => match result {
            Ok(result) => result,
            Err(_) => Err(MqError::Timeout { operation: "topology application", limit }),
        },
    };
    result.map_err(|error| -> ModuleError { Box::new(error) })?;
    tracing::info!(
        topology = %setup,
        policy = config.init().as_str(),
        elapsed_ms = started.elapsed().as_millis(),
        "message topology is applied"
    );
    Ok(())
}

fn is_finished(consumer: &MqConsumer) -> bool {
    matches!(
        consumer.state(),
        crate::consumer::MqConsumerState::Stopped | crate::consumer::MqConsumerState::Registered
    )
}

/// Предупреждения о сочетаниях, в которых подписка заведомо не повторится.
fn warn_about_modes(config: &MqConfig) {
    if config.init() == MqInit::None && config.watch() == Some(WatchMode::Placebo) {
        tracing::warn!(
            "mq.init is none and the watch mode is placebo: the dependency neither probes nor initializes; the connection opens on the first publication or consumer"
        );
    }
}

/// Запись режима наблюдения для сведений о модуле.
fn watch_name(mode: WatchMode) -> String {
    match mode {
        WatchMode::Full => "full",
        WatchMode::Once => "once",
        WatchMode::Placebo => "placebo",
        WatchMode::Startup => "startup",
        WatchMode::StartupThenObserve => "startupThenObserve",
    }
    .to_owned()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::watch_name;
    use redup_bootstrap::WatchMode;

    #[test]
    fn watch_names_follow_the_configuration_spelling() {
        assert_eq!(watch_name(WatchMode::Full), "full");
        assert_eq!(watch_name(WatchMode::Once), "once");
        assert_eq!(watch_name(WatchMode::Placebo), "placebo");
        assert_eq!(watch_name(WatchMode::Startup), "startup");
        assert_eq!(
            watch_name(WatchMode::StartupThenObserve),
            "startupThenObserve"
        );
    }
}
