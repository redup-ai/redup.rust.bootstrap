//! Уровень сообщения журнала.

use core::fmt;
use redup_config::Config;

/// Уровень сообщения журнала. Порядок вариантов — от подробного к важному; `Off` — не записывать
/// ничего.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Config)]
pub enum Level {
    /// Подробная трассировка: много сообщений на запрос.
    Trace,
    /// Диагностика: несколько сообщений на запрос.
    Debug,
    /// Значимое событие, не связанное с отдельным запросом.
    Info,
    /// Ошибка скомпенсирована, ответ неполный.
    Warn,
    /// Ошибка не обработана.
    Error,
    /// Ошибка неустранима: служба не исправит её сама и должна остановиться.
    Fatal,
    /// Ничего не записывать.
    Off,
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Trace => "Trace",
            Self::Debug => "Debug",
            Self::Info => "Info",
            Self::Warn => "Warn",
            Self::Error => "Error",
            Self::Fatal => "Fatal",
            Self::Off => "Off",
        })
    }
}

#[cfg(test)]
mod tests {
    use redup_config::{Source, load};

    use super::Level;

    #[test]
    fn level_is_read_in_lower_case() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(
            directory.path().join("config.yaml"),
            "logs:\n  level: warn\n",
        )
        .expect("the configuration file");
        let loaded = load::<crate::telemetry::LogsConfig>(&Source::directory(directory.path()))
            .expect("the configuration is accepted");
        assert_eq!(loaded.value.level(), Level::Warn);
    }

    #[test]
    fn level_is_written_as_in_the_journal() {
        assert_eq!(Level::Fatal.to_string(), "Fatal");
        assert_eq!(Level::Warn.to_string(), "Warn");
    }

    #[test]
    fn off_is_above_fatal() {
        assert!(Level::Off > Level::Fatal);
        assert!(Level::Fatal > Level::Error);
    }
}
