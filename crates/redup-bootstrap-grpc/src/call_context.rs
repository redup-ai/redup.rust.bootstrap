//! Контекст вызова: корреляция, глубина цепочки, крайний срок и транзит заголовков.

use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;
use tonic::metadata::MetadataMap;
use uuid::Uuid;

/// Заголовок с идентификатором корреляции.
pub const CORRELATION_HEADER: &str = "x-correlation-id";
/// Заголовок с идентификатором инстанса вызывающей стороны; сервер возвращает свой в трейлерах.
pub const INSTANCE_HEADER: &str = "redup-bootstrap-instance-id";
/// Заголовок глубины цепочки вызовов.
pub const CHAIN_LEVEL_HEADER: &str = "redup-bootstrap-chain-level";
/// Заголовок продолжения трассировки.
pub const TRACEPARENT_HEADER: &str = "traceparent";
/// Заголовок состояния трассировки.
pub const TRACESTATE_HEADER: &str = "tracestate";
/// Заголовок крайнего срока вызова.
pub const TIMEOUT_HEADER: &str = "grpc-timeout";

/// Предел суммарного размера транзитных заголовков: столько же отводит gRPC на метаданные.
pub const TRANSIT_LIMIT: usize = 4096;

/// Системные заголовки: по цепочке не передаются.
const SYSTEM: [&str; 6] = [
    CORRELATION_HEADER,
    INSTANCE_HEADER,
    CHAIN_LEVEL_HEADER,
    "user-agent",
    TRACEPARENT_HEADER,
    TRACESTATE_HEADER,
];

/// Идентификаторы трассировки текущего отрезка.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraceIds {
    /// Идентификатор трассировки.
    pub trace: [u8; 16],
    /// Идентификатор отрезка.
    pub span: [u8; 8],
    /// Признак записи трассировки.
    pub sampled: bool,
}

impl TraceIds {
    /// Идентификаторы новой трассировки.
    pub fn new() -> Self {
        Self {
            trace: *Uuid::new_v4().as_bytes(),
            span: random_span(),
            sampled: true,
        }
    }

    /// Идентификаторы продолжения трассировки `trace` с новым отрезком.
    pub fn child(trace: [u8; 16], sampled: bool) -> Self {
        Self {
            trace,
            span: random_span(),
            sampled,
        }
    }

    /// Значение заголовка `traceparent`.
    pub fn traceparent(&self) -> String {
        format!(
            "00-{}-{}-{:02x}",
            hex16(&self.trace),
            hex8(&self.span),
            u8::from(self.sampled)
        )
    }

    /// Читает `traceparent`: версия `00`, 32 hex-цифры трассировки, 16 — отрезка, флаги.
    pub fn parse(value: &str) -> Option<Self> {
        let mut parts = value.split('-');
        let version = parts.next()?;
        let trace = parts.next()?;
        let span = parts.next()?;
        let flags = parts.next()?;
        if version.len() != 2 || trace.len() != 32 || span.len() != 16 || flags.len() != 2 {
            return None;
        }
        let trace = unhex16(trace)?;
        let span = unhex8(span)?;
        let flags = u8::from_str_radix(flags, 16).ok()?;
        Some(Self {
            trace,
            span,
            sampled: flags & 0x01 != 0,
        })
    }
}

impl Default for TraceIds {
    fn default() -> Self {
        Self::new()
    }
}

/// Контекст входящего или исходящего вызова.
///
/// Передаётся явно: обработчик получает его из расширений запроса и передаёт клиенту, который
/// продолжает цепочку. Журнал берёт те же идентификаторы из текущего отрезка трассировки.
#[derive(Debug, Clone)]
pub struct CallContext {
    correlation_id: String,
    chain_level: u32,
    deadline: Option<Instant>,
    trace: TraceIds,
    transit: MetadataMap,
    token: CancellationToken,
}

impl CallContext {
    /// Контекст по частям. `chain_level` — глубина входящего вызова, 0 — вызова не было.
    pub fn new(
        correlation_id: impl Into<String>,
        chain_level: u32,
        deadline: Option<Instant>,
        trace: TraceIds,
        transit: MetadataMap,
        token: CancellationToken,
    ) -> Self {
        Self {
            correlation_id: correlation_id.into(),
            chain_level,
            deadline,
            trace,
            transit,
            token,
        }
    }

    /// Контекст вызова, начатого самим модулем: новый идентификатор корреляции и трассировки,
    /// без крайнего срока и транзитных заголовков.
    pub fn root() -> Self {
        Self::new(
            Uuid::new_v4().to_string(),
            0,
            None,
            TraceIds::new(),
            MetadataMap::new(),
            CancellationToken::new(),
        )
    }

    /// Контекст по заголовкам входящего вызова. `trace` — идентификаторы открытого отрезка.
    pub fn from_headers(headers: &http::HeaderMap, trace: TraceIds) -> Self {
        Self::from_headers_with(headers, trace, CancellationToken::new())
    }

    /// Контекст по заголовкам входящего вызова с токеном отмены `token`.
    pub fn from_headers_with(
        headers: &http::HeaderMap,
        trace: TraceIds,
        token: CancellationToken,
    ) -> Self {
        let correlation_id = headers
            .get(CORRELATION_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map_or_else(|| Uuid::new_v4().to_string(), str::to_owned);
        let chain_level = headers
            .get(CHAIN_LEVEL_HEADER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<u32>().ok())
            .unwrap_or(0);
        let deadline = Self::deadline_from(headers);
        let transit = transit_headers(headers);
        Self::new(correlation_id, chain_level, deadline, trace, transit, token)
    }

    /// Крайний срок по заголовку `grpc-timeout`; `None` — срок не задан.
    ///
    /// Нужен границе запроса до построения контекста: проверки вызова (например,
    /// аутентификация) должны укладываться в тот же срок, что и метод.
    pub fn deadline_from(headers: &http::HeaderMap) -> Option<Instant> {
        headers
            .get(TIMEOUT_HEADER)
            .and_then(|value| value.to_str().ok())
            .and_then(parse_timeout)
            .map(|timeout| Instant::now() + timeout)
    }

    /// Идентификатор корреляции.
    pub fn correlation_id(&self) -> &str {
        &self.correlation_id
    }

    /// Глубина входящего вызова: 0 — вызова не было.
    pub fn chain_level(&self) -> u32 {
        self.chain_level
    }

    /// Глубина исходящего вызова: на один больше входящей, 1 — если вызова не было.
    pub fn outgoing_chain_level(&self) -> u32 {
        self.chain_level.saturating_add(1)
    }

    /// Крайний срок вызова.
    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    /// Сколько осталось до крайнего срока; `None` — срок не задан.
    pub fn remaining(&self) -> Option<Duration> {
        self.deadline
            .map(|deadline| deadline.saturating_duration_since(Instant::now()))
    }

    /// Идентификаторы трассировки входящего отрезка.
    pub fn trace(&self) -> TraceIds {
        self.trace
    }

    /// Транзитные заголовки входящего вызова.
    pub fn transit(&self) -> &MetadataMap {
        &self.transit
    }

    /// Токен отмены вызова: отменяется по крайнему сроку и при остановке инстанса.
    pub fn token(&self) -> CancellationToken {
        self.token.clone()
    }
}

/// Отбирает транзитные заголовки: несистемные, не `grpc-*` и не служебные HTTP.
fn transit_headers(headers: &http::HeaderMap) -> MetadataMap {
    let mut transit = MetadataMap::new();
    let mut size = 0;
    for (name, value) in headers {
        let name_text = name.as_str();
        if SYSTEM.contains(&name_text)
            || name_text.starts_with("grpc-")
            || matches!(name_text, "content-type" | "te" | "accept-encoding")
        {
            continue;
        }
        size += name_text.len() + value.as_bytes().len();
        if size > TRANSIT_LIMIT {
            tracing::warn!(
                limit = TRANSIT_LIMIT,
                "the transit headers exceed the metadata limit and are not passed on"
            );
            return MetadataMap::new();
        }
        let Ok(key) = name_text.parse::<tonic::metadata::MetadataKey<tonic::metadata::Ascii>>()
        else {
            continue;
        };
        let Ok(value) = tonic::metadata::MetadataValue::try_from(value.as_bytes()) else {
            continue;
        };
        transit.insert(key, value);
    }
    transit
}

/// Разбирает `grpc-timeout`: 1–8 цифр и единица `H`, `M`, `S`, `m`, `u` или `n`.
pub(crate) fn parse_timeout(value: &str) -> Option<Duration> {
    let (digits, unit) = value.trim().split_at(value.trim().len().checked_sub(1)?);
    if digits.is_empty() || digits.len() > 8 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let amount = u32::try_from(digits.parse::<u64>().ok()?).ok()?;
    let unit = match unit {
        "H" => Duration::from_secs(3600),
        "M" => Duration::from_secs(60),
        "S" => Duration::from_secs(1),
        "m" => Duration::from_millis(1),
        "u" => Duration::from_micros(1),
        "n" => Duration::from_nanos(1),
        _ => return None,
    };
    unit.checked_mul(amount)
}

fn random_span() -> [u8; 8] {
    let uuid = Uuid::new_v4();
    let bytes = uuid.as_bytes();
    [
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]
}

fn hex16(bytes: &[u8; 16]) -> String {
    let mut text = String::with_capacity(32);
    for byte in bytes {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

fn hex8(bytes: &[u8; 8]) -> String {
    let mut text = String::with_capacity(16);
    for byte in bytes {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

fn unhex16(text: &str) -> Option<[u8; 16]> {
    let mut bytes = [0u8; 16];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(index * 2..index * 2 + 2)?, 16).ok()?;
    }
    Some(bytes)
}

fn unhex8(text: &str) -> Option<[u8; 8]> {
    let mut bytes = [0u8; 8];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(index * 2..index * 2 + 2)?, 16).ok()?;
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{CallContext, TraceIds, parse_timeout};

    #[test]
    fn timeout_is_read_in_all_units() {
        assert_eq!(parse_timeout("5S"), Some(Duration::from_secs(5)));
        assert_eq!(parse_timeout("100m"), Some(Duration::from_millis(100)));
        assert_eq!(parse_timeout("7u"), Some(Duration::from_micros(7)));
        assert_eq!(parse_timeout("3H"), Some(Duration::from_secs(3 * 3600)));
        assert_eq!(parse_timeout("3x"), None);
        assert_eq!(parse_timeout("123456789S"), None);
        assert_eq!(parse_timeout(""), None);
    }

    #[test]
    fn traceparent_round_trips() {
        let trace = TraceIds {
            trace: [0x11; 16],
            span: [0x22; 8],
            sampled: true,
        };
        assert_eq!(
            trace.traceparent(),
            "00-11111111111111111111111111111111-2222222222222222-01"
        );
        assert_eq!(TraceIds::parse(&trace.traceparent()), Some(trace));
        assert!(TraceIds::parse("00-broken").is_none());
    }

    #[test]
    fn headers_give_the_context() {
        let mut headers = http::HeaderMap::new();
        headers.insert(super::CORRELATION_HEADER, "abc".parse().expect("a header"));
        headers.insert(super::CHAIN_LEVEL_HEADER, "4".parse().expect("a header"));
        headers.insert(super::TIMEOUT_HEADER, "2S".parse().expect("a header"));
        headers.insert("x-transit", "value".parse().expect("a header"));
        headers.insert("user-agent", "peer".parse().expect("a header"));
        let context = CallContext::from_headers(&headers, TraceIds::new());
        assert_eq!(context.correlation_id(), "abc");
        assert_eq!(context.chain_level(), 4);
        assert_eq!(context.outgoing_chain_level(), 5);
        assert!(
            context
                .remaining()
                .is_some_and(|left| left <= Duration::from_secs(2))
        );
        assert_eq!(
            context
                .transit()
                .get("x-transit")
                .and_then(|value| value.to_str().ok()),
            Some("value")
        );
        assert!(context.transit().get("user-agent").is_none());
    }

    #[test]
    fn root_context_starts_a_chain() {
        let context = CallContext::root();
        assert_eq!(context.chain_level(), 0);
        assert_eq!(context.outgoing_chain_level(), 1);
        assert!(context.deadline().is_none());
    }
}
