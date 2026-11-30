//! Доставка сообщения обработчику и исход обработки.

use std::sync::Arc;
use std::time::Instant;

use http::HeaderMap;
use redup_bootstrap_grpc::{CORRELATION_HEADER, CallContext, TraceIds};
use tokio_util::sync::CancellationToken;

use crate::headers::{MqHeaderNames, MqHeaders};
use crate::properties::MqProperties;

/// Исход обработки доставки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MqOutcome {
    /// Обработано — `basic.ack`.
    Ack,
    /// Временная ошибка: копия в `{queue}.retry` с `x-attempt + 1`, оригинал подтверждается.
    /// При исчерпании попыток — [`MqOutcome::Reject`]. Без retry-очереди вырождается: первая
    /// неудача — [`MqOutcome::Requeue`], повторная доставка — [`MqOutcome::Reject`].
    Retry,
    /// «Не моя вина»: `basic.nack(requeue: true)` — обработчик не приступал к работе.
    Requeue,
    /// Отравленное сообщение: `basic.nack(requeue: false)` — в dead-letter-очередь, если она
    /// объявлена, иначе сообщение теряется.
    Reject,
}

impl MqOutcome {
    /// Написание исхода для журнала и меток метрик.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ack => "ack",
            Self::Retry => "retry",
            Self::Requeue => "requeue",
            Self::Reject => "reject",
        }
    }
}

/// Доставка сообщения обработчику.
///
/// Тело и заголовки разделяются между экземплярами: копия доставки в обработчик не копирует
/// payload. Подтверждение доставки выполняет пакет после возврата [`MqOutcome`].
#[derive(Clone, Debug)]
pub struct MqDelivery {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    body: Vec<u8>,
    properties: MqProperties,
    headers: MqHeaders,
    exchange: String,
    routing_key: String,
    delivery_tag: u64,
    redelivered: bool,
    attempt: u32,
    context: CallContext,
}

impl MqDelivery {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        body: Vec<u8>,
        properties: MqProperties,
        headers: MqHeaders,
        exchange: String,
        routing_key: String,
        delivery_tag: u64,
        redelivered: bool,
        token: CancellationToken,
        deadline: Option<Instant>,
    ) -> Self {
        let attempt = headers
            .integer_lossy(MqHeaderNames::ATTEMPT)
            .and_then(|attempt| u32::try_from(attempt).ok())
            .unwrap_or(1)
            .max(1);
        let origin_exchange = headers
            .string_lossy(MqHeaderNames::ORIGIN_EXCHANGE)
            .unwrap_or(exchange);
        let origin_routing_key = headers
            .string_lossy(MqHeaderNames::ORIGIN_ROUTING_KEY)
            .unwrap_or(routing_key);
        let context = context(&properties, &headers, token, deadline);
        Self {
            inner: Arc::new(Inner {
                body,
                properties,
                headers,
                exchange: origin_exchange,
                routing_key: origin_routing_key,
                delivery_tag,
                redelivered,
                attempt,
                context,
            }),
        }
    }

    /// Тело сообщения.
    pub fn body(&self) -> &[u8] {
        &self.inner.body
    }

    /// Свойства сообщения.
    pub fn properties(&self) -> &MqProperties {
        &self.inner.properties
    }

    /// Заголовки как пришли.
    pub fn headers(&self) -> &MqHeaders {
        &self.inner.headers
    }

    /// Исходный exchange: у копии повтора — из `x-origin-exchange`.
    pub fn exchange(&self) -> &str {
        &self.inner.exchange
    }

    /// Исходный routing key: у копии повтора — из `x-origin-routing-key`.
    pub fn routing_key(&self) -> &str {
        &self.inner.routing_key
    }

    /// Тег доставки на канале потребителя.
    pub fn delivery_tag(&self) -> u64 {
        self.inner.delivery_tag
    }

    /// Брокер уже отдавал это сообщение.
    pub fn redelivered(&self) -> bool {
        self.inner.redelivered
    }

    /// Номер попытки по `x-attempt`; 1 — первая доставка.
    pub fn attempt(&self) -> u32 {
        self.inner.attempt
    }

    /// Идентификатор сообщения для журнала.
    pub fn message_id(&self) -> Option<&str> {
        self.inner.properties.message_id()
    }

    /// Контекст доставки как входящего вызова: корреляция, транзитные заголовки и крайний срок.
    ///
    /// Контекст передаётся клиенту явно вместе с токеном обработчика: так исходящие вызовы
    /// продолжают цепочку доставки.
    pub fn context(&self) -> &CallContext {
        &self.inner.context
    }
}

/// Контекст доставки: корреляция из `correlation_id` (только GUID), транзитные строковые
/// заголовки сообщения и крайний срок `handleTimeout`.
fn context(
    properties: &MqProperties,
    headers: &MqHeaders,
    token: CancellationToken,
    deadline: Option<Instant>,
) -> CallContext {
    let mut incoming = HeaderMap::new();
    if let Some(correlation_id) = properties.correlation_id()
        && uuid::Uuid::parse_str(correlation_id).is_ok()
        && let Ok(value) = correlation_id.parse()
    {
        incoming.insert(CORRELATION_HEADER, value);
    }
    for (name, value) in headers.to_arguments().iter() {
        if !MqHeaderNames::is_transit(name) {
            continue;
        }
        let Some(text) = value.as_string() else {
            continue;
        };
        let Ok(name) = http::HeaderName::from_bytes(name.as_bytes()) else {
            continue;
        };
        if let Ok(value) = http::HeaderValue::from_str(text) {
            incoming.append(name, value);
        }
    }
    let base = CallContext::from_headers_with(&incoming, TraceIds::new(), token.clone());
    CallContext::new(
        base.correlation_id().to_owned(),
        base.chain_level(),
        deadline,
        base.trace(),
        base.transit().clone(),
        token,
    )
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use tokio_util::sync::CancellationToken;

    use super::{MqDelivery, MqOutcome};
    use crate::headers::MqHeaders;
    use crate::properties::MqProperties;

    fn delivery(properties: MqProperties, headers: MqHeaders) -> MqDelivery {
        MqDelivery::new(
            b"payload".to_vec(),
            properties,
            headers,
            "events".to_owned(),
            "notes.created".to_owned(),
            7,
            false,
            CancellationToken::new(),
            None,
        )
    }

    #[test]
    fn the_attempt_defaults_to_one_and_follows_the_header() {
        assert_eq!(
            delivery(MqProperties::default(), MqHeaders::default()).attempt(),
            1
        );
        let headers = MqHeaders::from_field_table(Some(
            &crate::MqArguments::new()
                .with(crate::MqHeaderNames::ATTEMPT, 3i64)
                .to_field_table(),
        ));
        assert_eq!(delivery(MqProperties::default(), headers).attempt(), 3);
    }

    #[test]
    fn origin_headers_replace_the_delivery_target() {
        let headers = MqHeaders::from_field_table(Some(
            &crate::MqArguments::new()
                .with(crate::MqHeaderNames::ORIGIN_EXCHANGE, "origin")
                .with(crate::MqHeaderNames::ORIGIN_ROUTING_KEY, "origin.key")
                .to_field_table(),
        ));
        let delivery = delivery(MqProperties::default(), headers);
        assert_eq!(delivery.exchange(), "origin");
        assert_eq!(delivery.routing_key(), "origin.key");
    }

    #[test]
    fn the_context_takes_a_guid_correlation_and_transit_headers() {
        let correlation = uuid::Uuid::new_v4().to_string();
        let basic =
            lapin::BasicProperties::default().with_correlation_id(correlation.as_str().into());
        let properties = MqProperties::from_basic(&basic);
        let headers = MqHeaders::from_field_table(Some(
            &crate::MqArguments::new()
                .with("x-request-id", "request")
                .with(crate::MqHeaderNames::ATTEMPT, 2i64)
                .to_field_table(),
        ));
        let delivery = delivery(properties, headers);
        assert_eq!(delivery.context().correlation_id(), correlation);
        assert!(delivery.context().transit().get("x-request-id").is_some());
        assert!(
            delivery
                .context()
                .transit()
                .get(crate::MqHeaderNames::ATTEMPT)
                .is_none()
        );
    }

    #[test]
    fn a_non_guid_correlation_starts_a_new_one() {
        let basic = lapin::BasicProperties::default().with_correlation_id("not-a-guid".into());
        let properties = MqProperties::from_basic(&basic);
        let delivery = delivery(properties, MqHeaders::default());
        assert_ne!(delivery.context().correlation_id(), "not-a-guid");
        assert!(uuid::Uuid::parse_str(delivery.context().correlation_id()).is_ok());
    }

    #[test]
    fn the_deadline_comes_from_the_handler_timeout() {
        let deadline = Instant::now() + Duration::from_secs(5);
        let delivery = MqDelivery::new(
            Vec::new(),
            MqProperties::default(),
            MqHeaders::default(),
            String::new(),
            String::new(),
            1,
            false,
            CancellationToken::new(),
            Some(deadline),
        );
        assert_eq!(delivery.context().deadline(), Some(deadline));
    }

    #[test]
    fn outcomes_are_named_for_metrics() {
        assert_eq!(MqOutcome::Ack.as_str(), "ack");
        assert_eq!(MqOutcome::Retry.as_str(), "retry");
        assert_eq!(MqOutcome::Requeue.as_str(), "requeue");
        assert_eq!(MqOutcome::Reject.as_str(), "reject");
    }
}
