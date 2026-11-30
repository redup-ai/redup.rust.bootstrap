//! Слой `tracing`: отбор событий, чтение полей спанов и сборка строки.
//!
//! Слой читает границу уровня по атомарному значению без блокировок; строка события собирается до
//! записи, пишется под замком одним `write_all`.

use tracing::Event;
use tracing::Id;
use tracing::Level as TracingLevel;
use tracing::Metadata;
use tracing::Subscriber;
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;

use super::Journal;
use super::LogMessage;
use super::Template;
use super::event_data::EventData;
use super::event_data::capture_text;
use super::human;
use super::json;
use super::row::Row;
use super::span_context::SpanContext;
use super::state::level_code;
use crate::telemetry::level::Level;

/// Служебные цели журнала: транспорт и его библиотеки.
const NOISY: [&str; 10] = [
    "h2",
    "hyper",
    "hyper_util",
    "mio",
    "opentelemetry",
    "reqwest",
    "rmcp",
    "rustls",
    "tonic",
    "tower",
];

/// Цель относится к транспорту или служебной библиотеке.
fn is_noisy(target: &str) -> bool {
    NOISY.iter().any(|prefix| {
        target == *prefix
            || target
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with("::"))
    })
}

impl<S> Layer<S> for Journal
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn enabled(&self, metadata: &Metadata<'_>, _context: Context<'_, S>) -> bool {
        let threshold = self.state.level_code();
        if threshold >= level_code(Level::Off) {
            return false;
        }
        // Транспорт и его библиотеки на подробных уровнях не засоряют журнал службы.
        if is_noisy(metadata.target()) && *metadata.level() > TracingLevel::WARN {
            return false;
        }
        if threshold <= level_code(Level::Error) {
            level_code(level_of(metadata.level())) >= threshold
        } else {
            // Граница `Fatal`: окончательное решение по маркеру — при обработке события.
            metadata.level() == &TracingLevel::ERROR
        }
    }

    fn on_new_span(
        &self,
        attributes: &tracing::span::Attributes<'_>,
        id: &Id,
        context: Context<'_, S>,
    ) {
        if let Some(span) = context.span(id) {
            let data = SpanContext::from_attributes(attributes);
            span.extensions_mut().insert(data);
        }
    }

    fn on_record(&self, id: &Id, values: &tracing::span::Record<'_>, context: Context<'_, S>) {
        if let Some(span) = context.span(id) {
            let mut extensions = span.extensions_mut();
            if let Some(data) = extensions.get_mut::<SpanContext>() {
                data.amend(values);
            } else {
                extensions.insert(SpanContext::from_record(values));
            }
        }
    }

    fn on_event(&self, event: &Event<'_>, context: Context<'_, S>) {
        let threshold = self.state.level_code();
        if threshold >= level_code(Level::Off) {
            return;
        }
        // Контекст запроса: спаны обходятся от события к корню, ближайший заполняет первым.
        let mut request = SpanContext::default();
        if let Some(scope) = context.event_scope(event) {
            for span in scope {
                if let Some(data) = span.extensions().get::<SpanContext>() {
                    request.merge_missing(data);
                }
            }
        }
        let data = EventData::collect(event);
        let level = if data.fatal && event.metadata().level() == &TracingLevel::ERROR {
            Level::Fatal
        } else {
            level_of(event.metadata().level())
        };
        if level_code(level) < threshold {
            return;
        }
        let moment = self.state.now();
        let (correlation_id, trace_id, span_id) = request.into_parts();
        let row = Row {
            moment,
            level,
            target: event.metadata().target().to_owned(),
            message: data.message,
            correlation_id,
            trace_id,
            span_id,
            exception: data.exception,
            properties: data.properties,
        };
        let mut line = String::new();
        match self.state.active_template() {
            Template::Json => json::line(&row, self.state.service(), &mut line),
            Template::Human | Template::Auto => human::line(&row, self.state.color(), &mut line),
        }
        line.push('\n');
        self.state.write_line(&line);
        if self.state.capture_has_receivers() {
            self.state.broadcast(LogMessage {
                timestamp: moment,
                level,
                message: row.message.clone(),
                correlation_id: row.correlation_id.clone(),
                exception: row.exception.as_ref().map(capture_text),
            });
        }
    }
}

/// Уровень журнала по уровню события `tracing`.
fn level_of(level: &TracingLevel) -> Level {
    match *level {
        TracingLevel::TRACE => Level::Trace,
        TracingLevel::DEBUG => Level::Debug,
        TracingLevel::INFO => Level::Info,
        TracingLevel::WARN => Level::Warn,
        TracingLevel::ERROR => Level::Error,
    }
}

#[cfg(test)]
mod tests {
    use super::is_noisy;

    #[test]
    fn transport_targets_are_noisy() {
        assert!(is_noisy("rmcp"));
        assert!(is_noisy("rmcp::transport"));
        assert!(is_noisy("h2::frame"));
        assert!(is_noisy("reqwest::connect"));
        assert!(!is_noisy("trial::api"));
        assert!(!is_noisy("rmcpx"));
    }
}
