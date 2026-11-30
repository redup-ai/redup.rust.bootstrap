//! Потребитель очереди: подписка, исходы доставки, повторы и дренаж.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use lapin::message::Delivery;
use lapin::options::{
    BasicAckOptions, BasicCancelOptions, BasicConsumeOptions, BasicNackOptions, BasicQosOptions,
};
use lapin::types::ShortString;
use lapin::{Channel, Consumer};
use redup_bootstrap::{DependencyState, LoadKind};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::delivery::{MqDelivery, MqOutcome};
use crate::error::MqError;
use crate::headers::MqHeaders;
use crate::properties::MqProperties;
use crate::queue::MqQueue;
use crate::shared::MqShared;

/// Значение `maxAttempts` «без предела».
pub const UNLIMITED_ATTEMPTS: u32 = u32::MAX;

/// Предел graceful-закрытия канала после дренажа.
const CHANNEL_CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
/// Пауза ожидания текущих обработчиков после отмены.
const LATE_CANCEL_GRACE: Duration = Duration::from_secs(1);
/// Шаг ожидания, пока обработчики завершатся.
const IDLE_STEP: Duration = Duration::from_millis(25);

/// Что делает обработчик доставки.
pub(crate) type Handler =
    Arc<dyn Fn(MqDelivery, CancellationToken) -> BoxFuture<'static, MqOutcome> + Send + Sync>;

/// Параметры потребителя; служба вкладывает их в свою секцию конфигурации.
#[derive(Debug, Clone)]
pub struct MqConsumeOptions {
    prefetch: u16,
    concurrency: u16,
    max_attempts: u32,
    handle_timeout: Option<Duration>,
    consumer_tag: Option<String>,
    on_exception: MqOutcome,
}

impl Default for MqConsumeOptions {
    fn default() -> Self {
        Self {
            prefetch: 1,
            concurrency: 1,
            max_attempts: 5,
            handle_timeout: None,
            consumer_tag: None,
            on_exception: MqOutcome::Retry,
        }
    }
}

impl MqConsumeOptions {
    /// Число неподтверждённых доставок на канал; разумно не меньше `concurrency`.
    pub fn prefetch(mut self, prefetch: u16) -> Self {
        self.prefetch = prefetch;
        self
    }

    /// Число одновременно исполняемых обработчиков.
    pub fn concurrency(mut self, concurrency: u16) -> Self {
        self.concurrency = concurrency;
        self
    }

    /// Предел попыток по `x-attempt`; [`UNLIMITED_ATTEMPTS`] — без предела.
    pub fn max_attempts(mut self, max_attempts: u32) -> Self {
        self.max_attempts = max_attempts;
        self
    }

    /// Предел на один обработчик: крайний срок контекста и отмена токена.
    pub fn handle_timeout(mut self, timeout: Duration) -> Self {
        self.handle_timeout = Some(timeout);
        self
    }

    /// Consumer tag; по умолчанию `{имя соединения}:{queue}`.
    pub fn consumer_tag(mut self, tag: impl Into<String>) -> Self {
        self.consumer_tag = Some(tag.into());
        self
    }

    /// Исход при панике обработчика; [`MqOutcome::Ack`] запрещён.
    pub fn on_exception(mut self, outcome: MqOutcome) -> Self {
        self.on_exception = outcome;
        self
    }

    /// Число неподтверждённых доставок.
    pub fn prefetch_value(&self) -> u16 {
        self.prefetch
    }

    /// Число одновременных обработчиков.
    pub fn concurrency_value(&self) -> u16 {
        self.concurrency
    }

    /// Предел попыток.
    pub fn max_attempts_value(&self) -> u32 {
        self.max_attempts
    }

    /// Предел обработчика.
    pub fn handle_timeout_value(&self) -> Option<Duration> {
        self.handle_timeout
    }

    /// Исход при панике.
    pub fn on_exception_value(&self) -> MqOutcome {
        self.on_exception
    }

    fn validate(&self) -> Result<(), MqError> {
        if self.prefetch == 0 {
            return Err(MqError::Consume("Prefetch must be at least 1.".to_owned()));
        }
        if self.concurrency == 0 {
            return Err(MqError::Consume(
                "Concurrency must be at least 1.".to_owned(),
            ));
        }
        if self.max_attempts == 0 {
            return Err(MqError::Consume(
                "MaxAttempts must be at least 1.".to_owned(),
            ));
        }
        if self.handle_timeout.is_some_and(|value| value.is_zero()) {
            return Err(MqError::Consume(
                "HandleTimeout must be null or positive.".to_owned(),
            ));
        }
        if self
            .consumer_tag
            .as_deref()
            .is_some_and(|tag| tag.trim().is_empty())
        {
            return Err(MqError::Consume(
                "ConsumerTag must be null or non-empty.".to_owned(),
            ));
        }
        if self.on_exception == MqOutcome::Ack {
            return Err(MqError::Consume(
                "OnException cannot be Ack: a failed message must not be acknowledged silently."
                    .to_owned(),
            ));
        }
        Ok(())
    }
}

/// Состояние потребителя.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MqConsumerState {
    /// Зарегистрирован, но не запущен.
    Registered,
    /// Устанавливает соединение или переподписывается.
    Connecting,
    /// Получает доставки.
    Consuming,
    /// Останавливается: новых доставок нет, текущие доработываются.
    Stopping,
    /// Остановлен.
    Stopped,
}

impl MqConsumerState {
    fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Connecting,
            2 => Self::Consuming,
            3 => Self::Stopping,
            4 => Self::Stopped,
            _ => Self::Registered,
        }
    }

    fn code(self) -> u8 {
        match self {
            Self::Registered => 0,
            Self::Connecting => 1,
            Self::Consuming => 2,
            Self::Stopping => 3,
            Self::Stopped => 4,
        }
    }

    /// Написание состояния для журнала и сведений.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Registered => "registered",
            Self::Connecting => "connecting",
            Self::Consuming => "consuming",
            Self::Stopping => "stopping",
            Self::Stopped => "stopped",
        }
    }
}

/// Потребитель очереди.
///
/// Регистрируется в [`crate::MqModule`] при сборке прикладного модуля и запускается
/// [`redup_bootstrap::Module::start`] модуля RabbitMQ. Подписка поддерживается сама: потерянный
/// канал, отменённый брокером потребитель и восстановление соединения не теряют очередь.
#[derive(Clone)]
pub struct MqConsumer {
    inner: Arc<Inner>,
}

struct Inner {
    shared: Arc<MqShared>,
    queue: String,
    options: MqConsumeOptions,
    handler: Handler,
    state: AtomicU8,
    generation: AtomicU64,
    in_flight: AtomicU64,
    in_flight_series: Arc<AtomicU64>,
    inflight: Mutex<HashMap<(u64, u64), ()>>,
    tasks: Mutex<Option<JoinHandle<()>>>,
    permits: Arc<Semaphore>,
    handlers: CancellationToken,
    last_error: Mutex<Option<String>>,
    consumed_ack: redup_bootstrap::Counter,
    consumed_retry: redup_bootstrap::Counter,
    consumed_requeue: redup_bootstrap::Counter,
    consumed_reject: redup_bootstrap::Counter,
    handle_duration: redup_bootstrap::Histogram,
    restarts: redup_bootstrap::Counter,
    restarts_count: AtomicU64,
}

impl MqConsumer {
    pub(crate) fn new(
        shared: Arc<MqShared>,
        queue: String,
        options: MqConsumeOptions,
        handler: Handler,
    ) -> Result<Self, MqError> {
        options.validate()?;
        if options.concurrency > options.prefetch {
            tracing::warn!(
                queue,
                concurrency = options.concurrency,
                prefetch = options.prefetch,
                "the consumer concurrency exceeds prefetch: at most prefetch handler(s) run concurrently"
            );
        }
        let in_flight_series = shared.metrics.inflight_series(&queue);
        let consumed_ack = shared.metrics.consumed_for_outcome(&queue, MqOutcome::Ack);
        let consumed_retry = shared
            .metrics
            .consumed_for_outcome(&queue, MqOutcome::Retry);
        let consumed_requeue = shared
            .metrics
            .consumed_for_outcome(&queue, MqOutcome::Requeue);
        let consumed_reject = shared
            .metrics
            .consumed_for_outcome(&queue, MqOutcome::Reject);
        let handle_duration = shared.metrics.handle_duration_for(&queue);
        let restarts = shared.metrics.restarts_for(&queue);
        let permits = Arc::new(Semaphore::new(usize::from(options.concurrency)));
        let handlers = shared.token.child_token();
        Ok(Self {
            inner: Arc::new(Inner {
                shared,
                queue: queue.clone(),
                options,
                handler,
                state: AtomicU8::new(MqConsumerState::Registered.code()),
                generation: AtomicU64::new(0),
                in_flight: AtomicU64::new(0),
                in_flight_series,
                inflight: Mutex::new(HashMap::new()),
                tasks: Mutex::new(None),
                permits,
                handlers,
                last_error: Mutex::new(None),
                consumed_ack,
                consumed_retry,
                consumed_requeue,
                consumed_reject,
                handle_duration,
                restarts,
                restarts_count: AtomicU64::new(0),
            }),
        })
    }

    /// Очередь.
    pub fn queue(&self) -> &str {
        &self.inner.queue
    }

    /// Состояние.
    pub fn state(&self) -> MqConsumerState {
        MqConsumerState::from_code(self.inner.state.load(Ordering::Acquire))
    }

    /// Доставок в обработке.
    pub fn in_flight(&self) -> u64 {
        self.inner.in_flight.load(Ordering::Relaxed)
    }

    /// Строка для сведений о модуле.
    pub fn describe(&self) -> String {
        let restarts = self.inner.restarts_total();
        let mut text = format!(
            "{}, inflight {}/{}, prefetch {}, restarts {restarts}",
            self.state().as_str(),
            self.in_flight(),
            self.inner.options.concurrency,
            self.inner.options.prefetch
        );
        if let Some(error) = lock(&self.inner.last_error).as_deref() {
            text.push_str(", last error: ");
            text.push_str(error);
        }
        text
    }

    /// Запустить цикл подписки; повторный вызов игнорируется.
    pub(crate) fn start(&self) {
        if self
            .inner
            .state
            .compare_exchange(
                MqConsumerState::Registered.code(),
                MqConsumerState::Connecting.code(),
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_err()
        {
            return;
        }
        self.inner.warn_about_setup();
        let inner = Arc::clone(&self.inner);
        let task = tokio::spawn(async move { run(inner).await });
        *lock(&self.inner.tasks) = Some(task);
    }

    /// Остановить и дождаться цикла подписки.
    pub(crate) async fn shutdown(&self) {
        self.inner
            .state
            .store(MqConsumerState::Stopping.code(), Ordering::Release);
        let task = lock(&self.inner.tasks).take();
        if let Some(mut task) = task {
            tokio::select! {
                _ = &mut task => {}
                _ = tokio::time::sleep(Duration::from_secs(3)) => {
                    task.abort();
                    tracing::warn!(
                        queue = %self.inner.queue,
                        "the consumer subscription loop did not stop within 3s"
                    );
                }
            }
        }
        self.inner
            .state
            .store(MqConsumerState::Stopped.code(), Ordering::Release);
    }
}

impl Inner {
    fn in_flight(&self) -> u64 {
        self.in_flight.load(Ordering::Relaxed)
    }

    fn set_state(&self, state: MqConsumerState) {
        self.state.store(state.code(), Ordering::Release);
    }

    fn restarts_total(&self) -> u64 {
        self.restarts_count.load(Ordering::Relaxed)
    }

    fn warn_about_setup(&self) {
        let Some(queue) = self.shared.setup.find_queue(&self.queue) else {
            tracing::info!(
                queue = %self.queue,
                "queue is not declared in the topology: retry and dead-letter queues are unknown"
            );
            return;
        };
        if queue.no_dead_letter() {
            tracing::info!(
                queue = %self.queue,
                "queue has no dead-letter queue by design: rejected messages will be dropped"
            );
        } else if queue.dead_letter_queue().is_none() {
            tracing::warn!(
                queue = %self.queue,
                retry = queue.retry_queue().is_some(),
                "no dead-letter queue is configured: rejected messages and exhausted retries will be lost"
            );
        }
        if let (Some(handle), Some(consumer)) =
            (self.options.handle_timeout, queue.consumer_timeout())
            && handle > consumer
        {
            tracing::warn!(
                queue = %self.queue,
                handle_timeout = ?handle,
                consumer_timeout = ?consumer,
                "handleTimeout exceeds the queue consumer timeout: the broker will close the channel first"
            );
        }
    }

    fn note_restart(&self, reason: &str) {
        let changed = {
            let mut last = lock(&self.last_error);
            let changed = last.as_deref() != Some(reason);
            *last = Some(reason.to_owned());
            changed
        };
        self.restarts.increment(1);
        self.restarts_count.fetch_add(1, Ordering::Relaxed);
        self.shared.set_consumer_problem(&self.queue, reason);
        if changed {
            tracing::warn!(
                queue = %self.queue,
                reason,
                "the consumer channel is closed; resubscribing"
            );
        }
    }

    fn clear_problem(&self) {
        *lock(&self.last_error) = None;
        self.shared.clear_consumer_problem(&self.queue);
    }

    fn register_inflight(&self, key: (u64, u64)) {
        lock(&self.inflight).insert(key, ());
        self.in_flight.fetch_add(1, Ordering::Relaxed);
        self.in_flight_series.fetch_add(1, Ordering::Relaxed);
    }

    /// Снять доставку с учёта; `false` — исход опоздал и отбрасывается.
    fn finish_inflight(&self, key: (u64, u64)) -> bool {
        let removed = lock(&self.inflight).remove(&key).is_some();
        if removed {
            self.in_flight.fetch_sub(1, Ordering::Relaxed);
            self.in_flight_series.fetch_sub(1, Ordering::Relaxed);
        }
        removed
    }

    fn remove_all_inflight(&self, generation: u64) -> Vec<u64> {
        let mut map = lock(&self.inflight);
        let keys: Vec<(u64, u64)> = map
            .keys()
            .copied()
            .filter(|(current, _)| *current == generation)
            .collect();
        let mut tags = Vec::with_capacity(keys.len());
        for key in keys {
            if map.remove(&key).is_some() {
                tags.push(key.1);
                self.in_flight.fetch_sub(1, Ordering::Relaxed);
                self.in_flight_series.fetch_sub(1, Ordering::Relaxed);
            }
        }
        let stale: Vec<(u64, u64)> = map.keys().copied().collect();
        for key in stale {
            if map.remove(&key).is_some() {
                self.in_flight.fetch_sub(1, Ordering::Relaxed);
                self.in_flight_series.fetch_sub(1, Ordering::Relaxed);
            }
        }
        tags
    }
}

/// Цикл подписки: соединение, канал, подписка и переподписка.
async fn run(inner: Arc<Inner>) {
    inner.set_state(MqConsumerState::Connecting);
    while !inner.shared.is_stopping() {
        if !wait_ready(&inner).await {
            break;
        }
        let generation = inner.generation.fetch_add(1, Ordering::Relaxed) + 1;
        match subscribe(&inner, generation).await {
            Ok(()) => {}
            Err(error) => {
                if inner.shared.is_stopping() {
                    break;
                }
                inner.note_restart(&error.to_string());
                inner.set_state(MqConsumerState::Connecting);
            }
        }
        if inner.shared.is_stopping() {
            break;
        }
        tokio::select! {
            biased;
            _ = inner.shared.drain.cancelled() => break,
            _ = inner.shared.token.cancelled() => break,
            _ = tokio::time::sleep(inner.shared.config.recovery_interval()) => {}
        }
    }
    inner.set_state(MqConsumerState::Stopped);
}

/// Дождаться готовности зависимости: до инициализации топологии очередь может не существовать.
///
/// `false` — модуль остановлен.
async fn wait_ready(inner: &Arc<Inner>) -> bool {
    let Some(dependency) = inner.shared.dependency() else {
        return true;
    };
    let mut changes = dependency.subscribe();
    loop {
        if dependency.state() == DependencyState::Up {
            return true;
        }
        tokio::select! {
            biased;
            _ = inner.shared.drain.cancelled() => return false,
            _ = inner.shared.token.cancelled() => return false,
            changed = changes.changed() => {
                if changed.is_err() {
                    return true;
                }
            }
        }
    }
}

/// Одна подписка: канал живёт до потери, отмены брокером или остановки.
async fn subscribe(inner: &Arc<Inner>, generation: u64) -> Result<(), MqError> {
    let connection = inner.shared.connection.ensure_open().await?;
    let channel = connection
        .create_channel()
        .await
        .map_err(MqError::Connect)?;
    channel
        .basic_qos(inner.options.prefetch, BasicQosOptions { global: false })
        .await
        .map_err(MqError::Connect)?;
    let tag = inner.options.consumer_tag.clone().unwrap_or_else(|| {
        format!(
            "{}:{}",
            inner.shared.connection.connection_name(),
            inner.queue
        )
    });
    let tag = ShortString::try_new(tag)
        .map_err(|error| MqError::Consume(format!("consumer tag: {error}")))?;
    let mut consumer = channel
        .basic_consume(
            ShortString::try_new(inner.queue.as_str())
                .map_err(|error| MqError::Consume(format!("queue name: {error}")))?,
            tag.clone(),
            BasicConsumeOptions::default(),
            Default::default(),
        )
        .await
        .map_err(MqError::Connect)?;
    inner.set_state(MqConsumerState::Consuming);
    inner.clear_problem();
    tracing::info!(
        queue = %inner.queue,
        tag = %tag,
        prefetch = inner.options.prefetch,
        concurrency = inner.options.concurrency,
        max_attempts = inner.options.max_attempts,
        "consuming queue"
    );

    let result = event_loop(inner, &channel, &mut consumer, generation).await;
    let _ = tokio::time::timeout(
        CHANNEL_CLOSE_TIMEOUT,
        channel.close(200, "consumer stopped".into()),
    )
    .await;
    result
}

/// Цикл чтения доставок и наблюдения за каналом.
async fn event_loop(
    inner: &Arc<Inner>,
    channel: &Channel,
    consumer: &mut Consumer,
    generation: u64,
) -> Result<(), MqError> {
    loop {
        if inner.shared.is_stopping() {
            stop_consuming(inner, channel, consumer, generation, true).await;
            return Ok(());
        }
        let permit = tokio::select! {
            biased;
            _ = inner.shared.drain.cancelled() => {
                stop_consuming(inner, channel, consumer, generation, true).await;
                return Ok(());
            }
            _ = inner.shared.token.cancelled() => {
                stop_consuming(inner, channel, consumer, generation, false).await;
                return Ok(());
            }
            permit = Arc::clone(&inner.permits).acquire_owned() => match permit {
                Ok(permit) => permit,
                Err(_) => return Err(MqError::Closed),
            },
        };
        let next = tokio::select! {
            biased;
            _ = inner.shared.drain.cancelled() => {
                drop(permit);
                stop_consuming(inner, channel, consumer, generation, true).await;
                return Ok(());
            }
            _ = inner.shared.token.cancelled() => {
                drop(permit);
                stop_consuming(inner, channel, consumer, generation, false).await;
                return Ok(());
            }
            item = consumer.next() => item,
        };
        match next {
            Some(Ok(delivery)) => dispatch(inner, delivery, generation, permit),
            Some(Err(error)) => {
                drop(permit);
                if !error.can_be_recovered() {
                    return Err(MqError::NotReady(format!(
                        "the consumer channel failed: {error}"
                    )));
                }
                let recovered = tokio::select! {
                    biased;
                    _ = inner.shared.drain.cancelled() => {
                        stop_consuming(inner, channel, consumer, generation, true).await;
                        return Ok(());
                    }
                    _ = inner.shared.token.cancelled() => {
                        stop_consuming(inner, channel, consumer, generation, false).await;
                        return Ok(());
                    }
                    result = channel.wait_for_recovery(error.clone()) => result,
                };
                match recovered {
                    Ok(()) => {}
                    Err(error) => {
                        return Err(MqError::NotReady(format!(
                            "the consumer channel is not recovered: {error}"
                        )));
                    }
                }
            }
            None => {
                drop(permit);
                return Err(MqError::NotReady(
                    "the consumer is cancelled by the broker (queue deleted?)".to_owned(),
                ));
            }
        }
    }
}

/// Передать доставку обработчику, не задерживая чтение канала.
fn dispatch(inner: &Arc<Inner>, delivery: Delivery, generation: u64, permit: OwnedSemaphorePermit) {
    let key = (generation, delivery.delivery_tag);
    inner.register_inflight(key);
    let inner = Arc::clone(inner);
    tokio::spawn(async move {
        handle(&inner, delivery, key, permit).await;
    });
}

/// Обработать доставку и применить исход.
async fn handle(
    inner: &Arc<Inner>,
    delivery: Delivery,
    key: (u64, u64),
    permit: OwnedSemaphorePermit,
) {
    let Delivery {
        delivery_tag,
        exchange,
        routing_key,
        redelivered,
        properties,
        data,
        acker,
    } = delivery;
    let headers = MqHeaders::from_field_table(properties.headers().as_ref());
    let properties = MqProperties::from_basic(&properties);
    let token = inner.handlers.child_token();
    let deadline = inner
        .options
        .handle_timeout
        .map(|limit| Instant::now() + limit);
    let delivery = MqDelivery::new(
        data,
        properties,
        headers,
        exchange.as_str().to_owned(),
        routing_key.as_str().to_owned(),
        delivery_tag,
        redelivered,
        token.clone(),
        deadline,
    );

    let started = Instant::now();
    let handler = Arc::clone(&inner.handler);
    let timeout = inner.options.handle_timeout;
    let delivery_for_handler = delivery.clone();
    let token_for_handler = token.clone();
    let work = inner.shared.load.work(LoadKind::Worker);
    let join = tokio::spawn(async move {
        let future = handler(delivery_for_handler, token_for_handler.clone());
        tokio::pin!(future);
        match timeout {
            Some(limit) => {
                tokio::select! {
                    outcome = &mut future => outcome,
                    _ = tokio::time::sleep(limit) => {
                        token_for_handler.cancel();
                        future.await
                    }
                }
            }
            None => future.await,
        }
    });
    let outcome = match join.await {
        Ok(outcome) => outcome,
        Err(error) => {
            tracing::error!(
                queue = %inner.queue,
                message = delivery.message_id().unwrap_or_default(),
                error = %error,
                "the delivery handler panicked"
            );
            inner.options.on_exception
        }
    };
    let elapsed = started.elapsed();
    drop(work);

    let effective = effective_outcome(inner, &delivery, outcome).await;
    let present = inner.finish_inflight(key);
    if !present {
        tracing::debug!(
            queue = %inner.queue,
            delivery_tag = delivery.delivery_tag(),
            outcome = effective.as_str(),
            "the late delivery outcome is dropped: the delivery was requeued at stop"
        );
        drop(permit);
        return;
    }

    let result = match effective {
        MqOutcome::Ack => acker.ack(BasicAckOptions::default()).await,
        MqOutcome::Retry | MqOutcome::Requeue => {
            acker
                .nack(BasicNackOptions {
                    multiple: false,
                    requeue: true,
                })
                .await
        }
        MqOutcome::Reject => {
            acker
                .nack(BasicNackOptions {
                    multiple: false,
                    requeue: false,
                })
                .await
        }
    };
    match result {
        Ok(true) => {}
        Ok(false) => tracing::debug!(
            queue = %inner.queue,
            delivery_tag = delivery.delivery_tag(),
            "the delivery acknowledgement is already used or poisoned"
        ),
        Err(error) => tracing::debug!(
            queue = %inner.queue,
            delivery_tag = delivery.delivery_tag(),
            outcome = effective.as_str(),
            error = %error,
            "the delivery acknowledgement failed: the broker will redeliver"
        ),
    }

    inner.consumed(effective).increment(1);
    inner.handle_duration.observe(elapsed.as_secs_f64());
    log_outcome(inner, &delivery, outcome, effective);
    drop(permit);
}

/// Исход с учётом политики повторов: копия в retry-очередь, предел попыток и остановка.
async fn effective_outcome(
    inner: &Arc<Inner>,
    delivery: &MqDelivery,
    requested: MqOutcome,
) -> MqOutcome {
    if requested != MqOutcome::Retry {
        return requested;
    }
    if inner.shared.is_stopping() {
        return MqOutcome::Requeue;
    }
    let Some(queue) = inner.shared.setup.find_queue(&inner.queue) else {
        return degenerate_retry(delivery);
    };
    let Some(_retry_queue) = queue.retry_queue() else {
        return degenerate_retry(delivery);
    };
    if delivery.attempt() >= inner.options.max_attempts {
        tracing::warn!(
            queue = %inner.queue,
            message = delivery.message_id().unwrap_or_default(),
            attempt = delivery.attempt(),
            max_attempts = inner.options.max_attempts,
            "the retry attempts are exhausted: rejecting"
        );
        return MqOutcome::Reject;
    }
    match inner.shared.publish_retry(queue, delivery).await {
        Ok(()) => MqOutcome::Ack,
        Err(error) => {
            tracing::warn!(
                queue = %inner.queue,
                message = delivery.message_id().unwrap_or_default(),
                attempt = delivery.attempt(),
                error = %error,
                "the retry copy is not published: requeueing the original"
            );
            MqOutcome::Requeue
        }
    }
}

/// Без retry-очереди: первая неудача — возврат в очередь, повторная — отказ.
fn degenerate_retry(delivery: &MqDelivery) -> MqOutcome {
    if delivery.redelivered() {
        MqOutcome::Reject
    } else {
        MqOutcome::Requeue
    }
}

/// Остановить приём и завершить или вернуть текущие доставки.
async fn stop_consuming(
    inner: &Arc<Inner>,
    channel: &Channel,
    consumer: &Consumer,
    generation: u64,
    graceful: bool,
) {
    inner.set_state(MqConsumerState::Stopping);
    if graceful {
        let _ = tokio::time::timeout(
            CHANNEL_CLOSE_TIMEOUT,
            channel.basic_cancel(consumer.tag(), BasicCancelOptions { nowait: false }),
        )
        .await;
        wait_idle(inner, &inner.shared.token, None).await;
    }
    if inner.in_flight() > 0 {
        inner.handlers.cancel();
        wait_idle(inner, &CancellationToken::new(), Some(LATE_CANCEL_GRACE)).await;
    }
    if inner.in_flight() > 0 {
        let tags = inner.remove_all_inflight(generation);
        let mut stuck = 0;
        for tag in tags {
            if channel
                .basic_nack(
                    tag,
                    BasicNackOptions {
                        multiple: false,
                        requeue: true,
                    },
                )
                .await
                .is_ok()
            {
                stuck += 1;
            }
        }
        if stuck > 0 {
            tracing::warn!(
                queue = %inner.queue,
                count = stuck,
                "in-flight deliveries did not finish within the drain timeout: requeued, late outcomes will be dropped"
            );
        }
    } else {
        inner.remove_all_inflight(generation);
    }
    inner.set_state(MqConsumerState::Connecting);
}

/// Ждать, пока число доставок в обработке станет нулевым.
async fn wait_idle(inner: &Inner, token: &CancellationToken, limit: Option<Duration>) {
    let deadline = limit.map(|limit| Instant::now() + limit);
    while inner.in_flight() > 0 {
        if token.is_cancelled() {
            return;
        }
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return;
        }
        tokio::select! {
            biased;
            _ = token.cancelled() => return,
            _ = tokio::time::sleep(IDLE_STEP) => {}
        }
    }
}

impl Inner {
    fn consumed(&self, outcome: MqOutcome) -> redup_bootstrap::Counter {
        match outcome {
            MqOutcome::Ack => self.consumed_ack.clone(),
            MqOutcome::Retry => self.consumed_retry.clone(),
            MqOutcome::Requeue => self.consumed_requeue.clone(),
            MqOutcome::Reject => self.consumed_reject.clone(),
        }
    }
}

fn log_outcome(inner: &Inner, delivery: &MqDelivery, requested: MqOutcome, effective: MqOutcome) {
    let what = if requested == effective {
        effective.as_str().to_owned()
    } else {
        format!("{} -> {}", requested.as_str(), effective.as_str())
    };
    if effective == MqOutcome::Reject {
        let target = inner
            .shared
            .setup
            .find_queue(&inner.queue)
            .and_then(MqQueue::dead_letter_queue)
            .map_or_else(
                || "dropped (no dead-letter queue)".to_owned(),
                |dead_letter| format!("dead-lettered to '{dead_letter}'"),
            );
        tracing::warn!(
            queue = %inner.queue,
            message = delivery.message_id().unwrap_or_default(),
            attempt = delivery.attempt(),
            target,
            "the message is rejected"
        );
        return;
    }
    tracing::debug!(
        queue = %inner.queue,
        delivery_tag = delivery.delivery_tag(),
        message = delivery.message_id().unwrap_or_default(),
        attempt = delivery.attempt(),
        outcome = what,
        "the delivery outcome is applied"
    );
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
