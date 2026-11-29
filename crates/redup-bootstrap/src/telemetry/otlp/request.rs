//! Отрезок запроса при экспорте: наследует трассировку родителя и отдаёт идентификаторы журналу.

use axum::http::HeaderMap;
use opentelemetry::trace::TraceContextExt as _;
use tracing::field::Empty;
use tracing_opentelemetry::OpenTelemetrySpanExt as _;

use crate::telemetry::otlp::parent;
use crate::telemetry::traceparent::{SpanId, TraceId, TraceParent, hex};

/// Заголовок с состоянием трассировки.
const STATE: &str = "tracestate";

/// Открывает отрезок запроса с корреляцией `correlation_id`: имя — маршрут `route`, родитель —
/// `parent`, если он был в заголовках.
///
/// Идентификаторы трассировки и отрезка берутся у созданного отрезка — это те же идентификаторы,
/// под которыми он уйдёт в коллектор. Если слоя экспорта нет в подписке (экспорт выключен), отрезок
/// остаётся локальным, и идентификаторы те же, что без экспорта: трассировка родителя или новая
/// пара `fresh`.
pub(crate) fn open(
    headers: &HeaderMap,
    route: &str,
    method: &str,
    remote: Option<TraceParent>,
    correlation_id: &str,
    fresh: (TraceId, SpanId),
) -> tracing::Span {
    let span = tracing::info_span!(
        "request",
        "otel.name" = %route,
        "otel.kind" = "server",
        http.route = route,
        http.method = method,
        http.status_code = Empty,
        correlation_id = correlation_id,
        trace_id = Empty,
        span_id = Empty,
    );
    let state = headers
        .get(STATE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if let Some(remote) = remote {
        // Слоя может не быть, или отрезок отфильтрован: родитель тогда просто не действует.
        let _ = span.set_parent(parent::context(remote, state));
    }
    let span_context = span.context().span().span_context().clone();
    let (trace_id, span_id) = if span_context.is_valid() {
        (
            span_context.trace_id().to_bytes(),
            span_context.span_id().to_bytes(),
        )
    } else {
        (remote.map_or(fresh.0, |remote| remote.trace_id), fresh.1)
    };
    span.record("trace_id", hex(&trace_id).as_str());
    span.record("span_id", hex(&span_id).as_str());
    span
}
