//! Стенд интеграционных проверок на живом RabbitMQ.

#![allow(
    dead_code,
    unreachable_pub,
    clippy::expect_used,
    clippy::too_many_arguments,
    clippy::panic,
    clippy::unwrap_used
)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lapin::options::{BasicGetOptions, QueueDeclareOptions};
use lapin::types::ShortString;
use lapin::{Channel, Queue};
use redup_bootstrap::{
    Builder, Context, DependencyRole, Health, Instance, Link, Module, ModuleError, NoSettings,
    Phase, Service, async_trait,
};
use redup_bootstrap_mq::testing::MqTestBroker;
use redup_bootstrap_mq::{MqConsumeOptions, MqDelivery, MqModule, MqOutcome, MqPublisher, MqSetup};
use redup_config::Source;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// Уникальный префикс прогона: имя стенда, идентификатор процесса и время.
pub fn unique_prefix(what: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "{what}_{}_{}_{}",
        std::process::id(),
        stamp,
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// Тестовый брокер и имена объектов прогона.
pub struct Broker {
    broker: MqTestBroker,
    prefix: String,
}

impl Broker {
    /// Брокер из окружения с уникальным префиксом.
    pub fn new(what: &str) -> Self {
        Self {
            broker: MqTestBroker::from_environment(what).expect("the test broker URL"),
            prefix: unique_prefix(what),
        }
    }

    /// Настройки подключения.
    pub fn config(&self) -> redup_bootstrap_mq::MqConfig {
        self.broker.config()
    }

    /// Имя объекта с префиксом прогона.
    pub fn name(&self, name: &str) -> String {
        format!("{}.{name}", self.prefix)
    }

    /// Имя соединения модуля: уникально для теста.
    pub fn connection_name(&self) -> &str {
        &self.prefix
    }

    /// Очистить очередь.
    pub async fn purge(&self, queue: &str) {
        self.broker.purge(queue).await.expect("the queue purge");
    }

    /// Удалить очередь, если она есть.
    pub async fn delete(&self, queue: &str) {
        self.broker.delete(queue).await.expect("the queue delete");
    }

    /// Канал стенда.
    pub async fn channel(&self) -> Channel {
        self.broker.channel().await.expect("a test channel")
    }

    /// Число готовых сообщений в очереди.
    pub async fn message_count(&self, queue: &str) -> u64 {
        let channel = self.channel().await;
        let declared: Queue = channel
            .queue_declare(
                short(queue),
                QueueDeclareOptions {
                    passive: true,
                    ..QueueDeclareOptions::default()
                },
                Default::default(),
            )
            .await
            .expect("a passive queue declare");
        u64::from(declared.message_count())
    }

    /// Очистить очередь до нуля, забирая сообщения без подтверждения.
    pub async fn drain_queue(&self, queue: &str) {
        let channel = self.channel().await;
        loop {
            let message = channel
                .basic_get(short(queue), BasicGetOptions { no_ack: true })
                .await
                .expect("a basic get");
            if message.is_none() {
                break;
            }
        }
    }

    /// Строка подключения к management API; `None` — переменная не задана.
    pub fn management_url(&self) -> String {
        std::env::var("REDUP_MQ_TEST_MANAGEMENT_URL")
            .unwrap_or_else(|_| "http://127.0.0.1:15672".to_owned())
    }

    /// Закрыть все соединения со стороны брокера; возвращает число закрытых.
    ///
    /// `0` — management API недоступен или соединений не нашлось.
    pub async fn close_connections(&self) -> usize {
        let user = self.config().username().to_owned();
        let password = self.config().password().unwrap_or_default().to_owned();
        let client = reqwest::Client::new();
        let Ok(mut url) = reqwest::Url::parse(&self.management_url()) else {
            return 0;
        };
        if let Ok(mut segments) = url.path_segments_mut() {
            segments.extend(["api", "connections"]);
        }
        let Ok(response) = client
            .get(url)
            .basic_auth(&user, Some(&password))
            .send()
            .await
        else {
            return 0;
        };
        let Ok(connections) = response.json::<Vec<serde_json::Value>>().await else {
            return 0;
        };
        let mut closed = 0;
        for connection in connections {
            let client_name = connection
                .get("client_properties")
                .and_then(|properties| properties.get("connection_name"))
                .and_then(|name| name.as_str());
            if client_name != Some(self.connection_name()) {
                continue;
            }
            let Some(name) = connection.get("name").and_then(|name| name.as_str()) else {
                continue;
            };
            let Ok(mut url) = reqwest::Url::parse(&self.management_url()) else {
                return closed;
            };
            if let Ok(mut segments) = url.path_segments_mut() {
                segments.extend(["api", "connections", name]);
            }
            let Ok(response) = client
                .delete(url)
                .basic_auth(&user, Some(&password))
                .send()
                .await
            else {
                continue;
            };
            if response.status().is_success() {
                closed += 1;
            }
        }
        closed
    }

    /// Конфигурация инстанса с секцией `mq`.
    pub fn yaml(&self, mq_extra: &str) -> String {
        let config = self.config();
        format!(
            "bootstrap:\n  rest: ~\n  watchers:\n    pullDelay: 100ms\n  control:\n    drainTimeout: 300ms\n\
             mq:\n\
             \x20 host: {}\n\
             \x20 port: {}\n\
             \x20 virtualHost: '{}'\n\
             \x20 username: {}\n\
             \x20 password: {}\n\
             \x20 connectionName: {}\n\
             \x20 initTimeout: 10s\n\
             \x20 connectTimeout: 2s\n\
             \x20 recoveryInterval: 500ms\n\
             {mq_extra}",
            config.host(),
            config.effective_port(),
            config.virtual_host(),
            config.username(),
            config.password().unwrap_or_default(),
            self.connection_name(),
        )
    }
}

/// Что делает обработчик: исход и пересылка доставки в тест.
pub type Outcome = Arc<dyn Fn(&MqDelivery) -> MqOutcome + Send + Sync>;

/// Аргументы модуля-обвязки.
pub struct HarnessArgs {
    /// Ссылка на модуль RabbitMQ.
    pub mq: Link<MqModule>,
    /// Очередь потребителя.
    pub queue: String,
    /// Exchange публикатора.
    pub exchange: String,
    /// Параметры потребителя.
    pub options: MqConsumeOptions,
    /// Исход обработчика.
    pub outcome: Outcome,
    /// Приёмник доставок.
    pub deliveries: UnboundedSender<MqDelivery>,
    /// Публикатор, созданный при сборке.
    pub publisher: Arc<OnceLock<MqPublisher>>,
    /// Публикатор без подтверждений.
    pub publisher_unconfirmed: Arc<OnceLock<MqPublisher>>,
    /// Обработчик ждёт сигнала, если он задан.
    pub gate: Option<Arc<tokio::sync::Notify>>,
    /// Сигнал о входе обработчика в доставку.
    pub started: Option<UnboundedSender<()>>,
}

/// Модуль-обвязка: регистрирует потребителя и публикатора и передаёт доставки тесту.
pub struct Harness;

#[async_trait]
impl Module for Harness {
    const NAME: &'static str = "Harness";
    type Config = NoSettings;
    type Args = HarnessArgs;

    async fn create(
        _: Self::Config,
        args: Self::Args,
        ctx: &mut Context<'_>,
    ) -> Result<Self, ModuleError> {
        let mq = args
            .mq
            .required()
            .map_err(|error| -> ModuleError { Box::new(error) })?;
        let health: Health = ctx.health();
        health.track(mq.dependency(), DependencyRole::Critical);
        health.set(Phase::Serving);

        let publisher = mq
            .publisher(&args.exchange, Default::default())
            .map_err(|error| -> ModuleError { Box::new(error) })?;
        let _ = args.publisher.set(publisher);
        let publisher_unconfirmed = mq
            .publisher(
                &args.exchange,
                redup_bootstrap_mq::MqPublishOptions::default().confirms(false),
            )
            .map_err(|error| -> ModuleError { Box::new(error) })?;
        let _ = args.publisher_unconfirmed.set(publisher_unconfirmed);

        let outcome = Arc::clone(&args.outcome);
        let deliveries = args.deliveries.clone();
        let gate = args.gate.clone();
        let started = args.started.clone();
        mq.consume(&args.queue, args.options, move |delivery, _token| {
            let outcome = Arc::clone(&outcome);
            let deliveries = deliveries.clone();
            let gate = gate.clone();
            let started = started.clone();
            async move {
                if let Some(started) = &started {
                    let _ = started.send(());
                }
                if let Some(gate) = &gate {
                    gate.notified().await;
                }
                let result = outcome(&delivery);
                let _ = deliveries.send(delivery);
                result
            }
        })
        .map_err(|error| -> ModuleError { Box::new(error) })?;
        Ok(Self)
    }
}

/// Собранный стенд.
pub struct Stand {
    /// Запущенный инстанс.
    pub instance: Instance,
    /// Приёмник доставок.
    pub deliveries: UnboundedReceiver<MqDelivery>,
    /// Публикатор обвязки.
    pub publisher: Arc<OnceLock<MqPublisher>>,
    /// Публикатор без подтверждений.
    pub publisher_unconfirmed: Arc<OnceLock<MqPublisher>>,
    /// Сигнал о входе обработчика в доставку.
    pub started: UnboundedReceiver<()>,
    /// Настройки подключения.
    pub config: redup_bootstrap_mq::MqConfig,
    directory: tempfile::TempDir,
}

impl Stand {
    /// Публикатор; сборка успела его создать.
    pub fn publisher(&self) -> MqPublisher {
        self.publisher.get().expect("the publisher").clone()
    }

    /// Публикатор без подтверждений.
    pub fn publisher_unconfirmed(&self) -> MqPublisher {
        self.publisher_unconfirmed
            .get()
            .expect("the unconfirmed publisher")
            .clone()
    }

    /// Дождаться доставки.
    pub async fn delivery(&mut self, limit: Duration) -> MqDelivery {
        tokio::time::timeout(limit, self.deliveries.recv())
            .await
            .expect("a delivery within the limit")
            .expect("the delivery channel is open")
    }

    /// Сообщений в канале нет в течение `limit`.
    pub async fn no_delivery(&mut self, limit: Duration) {
        if let Ok(delivery) = tokio::time::timeout(limit, self.deliveries.recv()).await {
            panic!("an unexpected delivery: {delivery:?}");
        }
    }

    /// Каталог конфигурации живёт, пока жив стенд.
    pub fn directory(&self) -> PathBuf {
        self.directory.path().to_path_buf()
    }

    /// Остановить инстанс.
    pub async fn stop(mut self) {
        self.instance.stop().await;
    }
}

/// Собрать и запустить стенд.
pub async fn stand(
    broker: &Broker,
    setup: MqSetup,
    queue: &str,
    exchange: &str,
    options: MqConsumeOptions,
    outcome: Outcome,
    mq_extra: &str,
) -> Stand {
    stand_with(
        broker, setup, queue, exchange, options, outcome, mq_extra, None, false,
    )
    .await
}

/// Собрать стенд с дополнительным поведением обработчика.
pub async fn stand_with(
    broker: &Broker,
    setup: MqSetup,
    queue: &str,
    exchange: &str,
    options: MqConsumeOptions,
    outcome: Outcome,
    mq_extra: &str,
    gate: Option<Arc<tokio::sync::Notify>>,
    started: bool,
) -> Stand {
    let directory = tempfile::tempdir().expect("a temporary directory");
    std::fs::write(directory.path().join("config.yaml"), broker.yaml(mq_extra))
        .expect("a configuration file");
    let source = Source::directory(directory.path());
    let mut builder = Builder::new(&source, Service::new("trial", "0.0.0")).expect("a builder");
    let mq = builder
        .optional::<MqModule>(setup)
        .await
        .expect("the MQ module");
    let (sender, deliveries) = unbounded_channel();
    let (started_sender, started_receiver) = unbounded_channel();
    let publisher = Arc::new(OnceLock::new());
    let publisher_unconfirmed = Arc::new(OnceLock::new());
    builder
        .add::<Harness>(HarnessArgs {
            mq,
            queue: queue.to_owned(),
            exchange: exchange.to_owned(),
            options,
            outcome,
            deliveries: sender,
            publisher: Arc::clone(&publisher),
            publisher_unconfirmed: Arc::clone(&publisher_unconfirmed),
            gate,
            started: started.then_some(started_sender),
        })
        .await
        .expect("the harness module");
    let mut instance = builder.build();
    instance.start().await.expect("a started instance");
    let started = std::time::Instant::now();
    while !instance.snapshot().readiness().is_serving() {
        if started.elapsed() >= Duration::from_secs(10) {
            panic!(
                "the instance is not serving: {:?}",
                instance.snapshot().readiness()
            );
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    Stand {
        instance,
        deliveries,
        publisher,
        publisher_unconfirmed,
        started: started_receiver,
        config: broker.config(),
        directory,
    }
}

/// ShortString для проверок.
pub fn short(value: &str) -> ShortString {
    ShortString::try_new(value).expect("a short string")
}

/// Дождаться, пока число готовых сообщений в очереди станет хотя бы `count`.
pub async fn wait_messages(broker: &Broker, queue: &str, count: u64, limit: Duration) -> u64 {
    let started = std::time::Instant::now();
    loop {
        let current = broker.message_count(queue).await;
        if current >= count {
            return current;
        }
        if started.elapsed() >= limit {
            panic!("queue '{queue}' has {current} ready message(s), expected at least {count}");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}
