//! Слой `tracing`: отбор событий, сборка строки и передача приёмнику.

use tracing::Subscriber;
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;

use super::capture;
use super::fields::Fields;
use super::format;
use super::global;
use super::level::Level;

/// Слой журнала утилиты.
pub(crate) struct CliLayer;

/// Служебные цели журнала, которые не относятся к работе утилиты.
const NOISY: [&str; 9] = [
    "h2",
    "hyper",
    "hyper_util",
    "mio",
    "opentelemetry",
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

impl<S: Subscriber> Layer<S> for CliLayer {
    fn enabled(&self, metadata: &tracing::Metadata<'_>, _context: Context<'_, S>) -> bool {
        // Транспортные и служебные библиотеки на подробных уровнях не засоряют журнал утилиты.
        if is_noisy(metadata.target()) {
            return false;
        }
        let Some(global) = global::get() else {
            return false;
        };
        let level = global.level();
        match level {
            Level::Off => false,
            // Окончательное решение по `Fatal` принимается при обработке события: маркер — поле.
            Level::Fatal => metadata.level() == &tracing::Level::ERROR,
            // Порядок уровней `tracing` обратен словесному: `ERROR` меньше `INFO`.
            _ => level.tracing().is_some_and(|min| metadata.level() <= &min),
        }
    }

    fn on_event(&self, event: &tracing::Event<'_>, _context: Context<'_, S>) {
        let Some(global) = global::get() else {
            return;
        };
        let config = global.config();
        if config.level == Level::Off {
            return;
        }
        let fields = Fields::collect(event);
        let level = if fields.fatal && event.metadata().level() == &tracing::Level::ERROR {
            Level::Fatal
        } else {
            Level::from_tracing(event.metadata().level())
        };
        if level < config.level {
            return;
        }
        let mut message = fields.message;
        if let Some(error) = fields.error {
            if message.is_empty() {
                message = error;
            } else {
                message.push_str(": ");
                message.push_str(&error);
            }
        }
        let line = format::line(
            &config,
            global.started(),
            level,
            event.metadata().target(),
            &message,
        );
        global.sink().log(level, &line);
        capture::push_if_active(level, &crate::ansi::strip(&line));
    }
}

#[cfg(test)]
mod tests {
    use super::is_noisy;

    #[test]
    fn transport_targets_are_filtered() {
        assert!(is_noisy("h2::frame"));
        assert!(is_noisy("rmcp"));
        assert!(!is_noisy("redup_bootstrap_cli::commands::ping"));
        assert!(!is_noisy("h2x"));
    }
}
