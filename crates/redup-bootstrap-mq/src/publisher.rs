//! Публикатор: свой канал с подтверждениями, mandatory и разбором отказов.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use lapin::options::{BasicPublishOptions, ConfirmSelectOptions};
use lapin::types::ShortString;
use lapin::{BasicProperties, Channel, Confirmation};
use serde::Serialize;
use tokio_util::sync::CancellationToken;

use crate::delivery::MqDelivery;
use crate::error::{MqError, MqPublishError, MqPublishFailure};
use crate::message::MqMessage;
use crate::serialize::{JsonSerializer, MqSerializer};
use crate::shared::MqShared;

/// Переопределения умолчаний сообщения для издателя.
#[derive(Debug, Clone)]
pub struct MqPublishOptions {
    confirms: bool,
}

impl Default for MqPublishOptions {
    fn default() -> Self {
        Self { confirms: true }
    }
}

impl MqPublishOptions {
    /// Подтверждения и `mandatory`: отказы (`Unrouted`/`Nacked`) возвращаются ошибкой.
    /// `false` — fire-and-forget для потоков, где потеря допустима.
    pub fn confirms(mut self, confirms: bool) -> Self {
        self.confirms = confirms;
        self
    }

    /// Включены ли подтверждения.
    pub fn is_confirms(&self) -> bool {
        self.confirms
    }
}

/// Публикатор в exchange.
///
/// Канал открывается лениво при первой публикации; при включённых подтверждениях публикация
/// ждёт ответа брокера. Отказ — ошибка [`MqError::Publish`], а не статус: вызывающий обязан
/// её обработать.
#[derive(Clone)]
pub struct MqPublisher {
    inner: Arc<Inner>,
}

struct Inner {
    shared: Arc<MqShared>,
    exchange: String,
    options: MqPublishOptions,
    channel: tokio::sync::Mutex<Option<Channel>>,
    published_ok: redup_bootstrap::Counter,
    published_unrouted: redup_bootstrap::Counter,
    published_nacked: redup_bootstrap::Counter,
    published_timeout: redup_bootstrap::Counter,
    publish_duration: redup_bootstrap::Histogram,
    published: AtomicU64,
    failed: AtomicU64,
}

impl MqPublisher {
    /// Публикатор в exchange `exchange`; пустая строка — default exchange.
    pub(crate) fn new(shared: Arc<MqShared>, exchange: String, options: MqPublishOptions) -> Self {
        let metrics = &shared.metrics;
        let published_ok = metrics.published_for_result(&exchange, "ok");
        let published_unrouted = metrics.published_for_result(&exchange, "unrouted");
        let published_nacked = metrics.published_for_result(&exchange, "nacked");
        let published_timeout = metrics.published_for_result(&exchange, "timeout");
        let publish_duration = metrics.publish_duration_for(&exchange);
        Self {
            inner: Arc::new(Inner {
                shared,
                exchange,
                options,
                channel: tokio::sync::Mutex::new(None),
                published_ok,
                published_unrouted,
                published_nacked,
                published_timeout,
                publish_duration,
                published: AtomicU64::new(0),
                failed: AtomicU64::new(0),
            }),
        }
    }

    /// Exchange; пустая строка — default.
    pub fn exchange(&self) -> &str {
        &self.inner.exchange
    }

    /// Строка для сведений о модуле.
    pub fn describe(&self) -> String {
        let open = self
            .inner
            .channel
            .try_lock()
            .ok()
            .and_then(|slot| slot.as_ref().map(|channel| channel.status().connected()))
            .unwrap_or(false);
        format!(
            "published {}, failed {}, confirms {}, channel {}",
            self.inner.published.load(Ordering::Relaxed),
            self.inner.failed.load(Ordering::Relaxed),
            if self.inner.options.confirms {
                "on"
            } else {
                "off"
            },
            if open { "open" } else { "closed" }
        )
    }

    /// Опубликовать сырое тело.
    ///
    /// # Ошибки
    ///
    /// [`MqError::Publish`] — сообщение не принято (`Unrouted`, `Nacked`, `Timeout`);
    /// [`MqError::Cancelled`] — публикация отменена; [`MqError::Connect`] — канал не открыт.
    pub async fn publish(
        &self,
        routing_key: &str,
        body: &[u8],
        message: Option<&MqMessage>,
        token: &CancellationToken,
    ) -> Result<(), MqError> {
        let properties = message.map_or_else(
            || MqMessage::new().to_basic("application/octet-stream"),
            |message| message.to_basic("application/octet-stream"),
        );
        self.send(routing_key, properties, body, token).await
    }

    /// Опубликовать значение сериализатором `serializer`.
    ///
    /// # Ошибки
    ///
    /// [`MqError::Serialize`] — значение не сериализовано; далее как у [`MqPublisher::publish`].
    pub async fn publish_with<T, S>(
        &self,
        routing_key: &str,
        value: &T,
        serializer: &S,
        message: Option<&MqMessage>,
        token: &CancellationToken,
    ) -> Result<(), MqError>
    where
        S: MqSerializer<T>,
    {
        let body = serializer.serialize(value)?;
        let properties = message.map_or_else(
            || MqMessage::new().to_basic(serializer.content_type()),
            |message| message.to_basic(serializer.content_type()),
        );
        self.send(routing_key, properties, &body, token).await
    }

    /// Опубликовать значение как JSON.
    ///
    /// # Ошибки
    ///
    /// [`MqError::Serialize`] — значение не сериализовано; далее как у [`MqPublisher::publish`].
    pub async fn publish_json<T>(
        &self,
        routing_key: &str,
        value: &T,
        message: Option<&MqMessage>,
        token: &CancellationToken,
    ) -> Result<(), MqError>
    where
        T: Serialize + serde::de::DeserializeOwned + Send + Sync,
    {
        self.publish_with(routing_key, value, &JsonSerializer::new(), message, token)
            .await
    }

    /// Опубликовать готовые свойства: копию сообщения для повтора.
    pub(crate) async fn publish_raw(
        &self,
        routing_key: &str,
        properties: BasicProperties,
        body: &[u8],
        token: &CancellationToken,
    ) -> Result<(), MqError> {
        self.send(routing_key, properties, body, token).await
    }

    /// Опубликовать доставку как есть (для нужд тестов и инструментов).
    pub async fn republish(
        &self,
        routing_key: &str,
        delivery: &MqDelivery,
        token: &CancellationToken,
    ) -> Result<(), MqError> {
        let properties = delivery.properties().to_basic(delivery.headers());
        self.send(routing_key, properties, delivery.body(), token)
            .await
    }

    /// Закрыть канал публикатора.
    pub(crate) async fn close(&self) {
        let channel = self.inner.channel.lock().await.take();
        if let Some(channel) = channel {
            let _ = tokio::time::timeout(
                Duration::from_secs(2),
                channel.close(200, "service shutdown".into()),
            )
            .await;
        }
    }

    async fn send(
        &self,
        routing_key: &str,
        properties: BasicProperties,
        body: &[u8],
        token: &CancellationToken,
    ) -> Result<(), MqError> {
        let exchange = ShortString::try_new(self.inner.exchange.as_str())
            .map_err(|error| MqError::Invalid(format!("exchange: {error}")))?;
        let routing_key = ShortString::try_new(routing_key)
            .map_err(|error| MqError::Invalid(format!("routing key: {error}")))?;
        let limit = self.inner.shared.config.publish_timeout();
        let started = Instant::now();
        let deadline = started + limit;
        let mandatory = self.inner.options.confirms;
        let mut last_error: Option<lapin::Error> = None;

        loop {
            if token.is_cancelled() {
                self.report_timeout(started);
                return Err(MqError::Cancelled);
            }
            let channel = match self.channel(deadline, token).await {
                Ok(channel) => channel,
                Err(error) => {
                    self.report_timeout(started);
                    return Err(error);
                }
            };
            let publish = channel
                .basic_publish(
                    exchange.clone(),
                    routing_key.clone(),
                    BasicPublishOptions {
                        mandatory,
                        ..BasicPublishOptions::default()
                    },
                    body,
                    properties.clone(),
                )
                .await;
            let confirm = match publish {
                Ok(confirm) => confirm,
                Err(error) => {
                    let recoverable = error.can_be_recovered();
                    last_error = Some(error);
                    self.drop_channel().await;
                    if !recoverable || !self.wait_retry(deadline, token).await {
                        return self.timeout(started, routing_key.as_str(), last_error);
                    }
                    continue;
                }
            };
            let remaining = match time_left(deadline) {
                Some(remaining) if !remaining.is_zero() => remaining,
                _ => return self.timeout(started, routing_key.as_str(), last_error),
            };
            let confirmation = tokio::select! {
                biased;
                _ = token.cancelled() => {
                    self.report_timeout(started);
                    return Err(MqError::Cancelled);
                }
                result = tokio::time::timeout(remaining, confirm) => match result {
                    Ok(Ok(confirmation)) => Ok(confirmation),
                    Ok(Err(error)) => Err(error),
                    Err(_) => {
                        return self.timeout(started, routing_key.as_str(), last_error);
                    }
                }
            };
            match confirmation {
                Ok(confirmation) => {
                    return self.classify(confirmation, routing_key.as_str(), started);
                }
                Err(error) => {
                    let recoverable = error.can_be_recovered();
                    last_error = Some(error);
                    self.drop_channel().await;
                    if !recoverable || !self.wait_retry(deadline, token).await {
                        return self.timeout(started, routing_key.as_str(), last_error);
                    }
                }
            }
        }
    }

    /// Канал публикатора: подключённый и с включёнными подтверждениями.
    async fn channel(
        &self,
        deadline: Instant,
        token: &CancellationToken,
    ) -> Result<Channel, MqError> {
        let mut slot = self.inner.channel.lock().await;
        if let Some(channel) = slot.as_ref()
            && channel.status().connected()
        {
            return Ok(channel.clone());
        }
        if let Some(stale) = slot.take() {
            drop(stale);
        }
        let remaining = time_left(deadline).ok_or(MqError::Timeout {
            operation: "publication",
            limit: self.inner.shared.config.publish_timeout(),
        })?;
        let connection = self
            .inner
            .shared
            .connection
            .wait_open(remaining, token)
            .await?;
        let remaining = time_left(deadline).ok_or(MqError::Timeout {
            operation: "publication",
            limit: self.inner.shared.config.publish_timeout(),
        })?;
        let channel = match tokio::time::timeout(remaining, connection.create_channel()).await {
            Ok(Ok(channel)) => channel,
            Ok(Err(error)) => return Err(MqError::Connect(error)),
            Err(_) => {
                return Err(MqError::Timeout {
                    operation: "publication channel",
                    limit: remaining,
                });
            }
        };
        if self.inner.options.confirms {
            let remaining = time_left(deadline).ok_or(MqError::Timeout {
                operation: "publication",
                limit: self.inner.shared.config.publish_timeout(),
            })?;
            match tokio::time::timeout(
                remaining,
                channel.confirm_select(ConfirmSelectOptions::default()),
            )
            .await
            {
                Ok(Ok(())) => {}
                Ok(Err(error)) => return Err(MqError::Connect(error)),
                Err(_) => {
                    return Err(MqError::Timeout {
                        operation: "publisher confirms",
                        limit: remaining,
                    });
                }
            }
        }
        *slot = Some(channel.clone());
        Ok(channel)
    }

    async fn drop_channel(&self) {
        let channel = self.inner.channel.lock().await.take();
        drop(channel);
    }

    /// Подождать перед повтором; `false` — предел публикации исчерпан.
    async fn wait_retry(&self, deadline: Instant, token: &CancellationToken) -> bool {
        let Some(remaining) = time_left(deadline) else {
            return false;
        };
        if remaining.is_zero() {
            return false;
        }
        tokio::select! {
            biased;
            _ = token.cancelled() => false,
            _ = tokio::time::sleep(Duration::from_millis(100).min(remaining)) => true,
        }
    }

    fn classify(
        &self,
        confirmation: Confirmation,
        routing_key: &str,
        started: Instant,
    ) -> Result<(), MqError> {
        let returned = match &confirmation {
            Confirmation::Ack(message) | Confirmation::Nack(message) => message.is_some(),
            Confirmation::NotRequested => false,
        };
        if returned {
            self.report_failure(started, &self.inner.published_unrouted);
            return Err(MqError::Publish(MqPublishError::new(
                MqPublishFailure::Unrouted,
                self.inner.exchange.clone(),
                routing_key,
                "the broker returned the message: no queue is bound to the routing key",
                None,
            )));
        }
        match confirmation {
            Confirmation::Ack(_) | Confirmation::NotRequested => {
                self.report_success(started);
                Ok(())
            }
            Confirmation::Nack(_) => {
                self.report_failure(started, &self.inner.published_nacked);
                Err(MqError::Publish(MqPublishError::new(
                    MqPublishFailure::Nacked,
                    self.inner.exchange.clone(),
                    routing_key,
                    "the broker nacked the message",
                    None,
                )))
            }
        }
    }

    fn timeout(
        &self,
        started: Instant,
        routing_key: &str,
        source: Option<lapin::Error>,
    ) -> Result<(), MqError> {
        self.report_failure(started, &self.inner.published_timeout);
        let limit = self.inner.shared.config.publish_timeout();
        Err(MqError::Publish(MqPublishError::new(
            MqPublishFailure::Timeout,
            self.inner.exchange.clone(),
            routing_key,
            format!(
                "publication did not complete within {limit:?}: the broker is blocked, \
                 the connection is recovering or not open yet"
            ),
            source.map(|error| -> Box<dyn std::error::Error + Send + Sync> { Box::new(error) }),
        )))
    }

    fn report_success(&self, started: Instant) {
        self.inner.published.fetch_add(1, Ordering::Relaxed);
        self.inner.published_ok.increment(1);
        self.inner
            .publish_duration
            .observe(started.elapsed().as_secs_f64());
    }

    fn report_failure(&self, started: Instant, counter: &redup_bootstrap::Counter) {
        self.inner.failed.fetch_add(1, Ordering::Relaxed);
        counter.increment(1);
        self.inner
            .publish_duration
            .observe(started.elapsed().as_secs_f64());
    }

    fn report_timeout(&self, started: Instant) {
        self.report_failure(started, &self.inner.published_timeout);
    }
}

impl std::fmt::Debug for MqPublisher {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MqPublisher")
            .field("exchange", &self.inner.exchange)
            .field("confirms", &self.inner.options.confirms)
            .finish()
    }
}

/// Остаток до предела; `None` — предел исчерпан.
fn time_left(deadline: Instant) -> Option<Duration> {
    let now = Instant::now();
    (now < deadline).then(|| deadline - now)
}
