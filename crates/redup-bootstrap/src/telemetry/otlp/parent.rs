//! Родительский контекст запроса: трассировка и отрезок из заголовка `traceparent`.

use std::str::FromStr as _;

use opentelemetry::Context;
use opentelemetry::trace::{
    SpanContext, SpanId, TraceContextExt as _, TraceFlags, TraceId, TraceState,
};

use crate::telemetry::traceparent::TraceParent;

/// Родительский контекст запроса: отрезок, созданный под ним, уходит в коллектор в трассировке
/// родителя. Повреждённое состояние трассировки `state` (заголовок `tracestate`) заменяется
/// пустым.
pub(crate) fn context(parent: TraceParent, state: &str) -> Context {
    let trace_state = TraceState::from_str(state).unwrap_or(TraceState::NONE);
    let trace_flags = if parent.sampled {
        TraceFlags::SAMPLED
    } else {
        TraceFlags::NOT_SAMPLED
    };
    let span_context = SpanContext::new(
        TraceId::from_bytes(parent.trace_id),
        SpanId::from_bytes(parent.span_id),
        trace_flags,
        true,
        trace_state,
    );
    Context::new().with_remote_span_context(span_context)
}
