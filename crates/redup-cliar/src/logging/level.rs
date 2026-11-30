//! Уровни журнала утилиты.

use std::fmt;
use std::str::FromStr;

/// Уровень журнала.
///
/// Порядок — от подробного к краткому: `Trace` ниже `Debug`, `Off` выше всех. Граница «не ниже»
/// означает `уровень >= границы`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Подробная трассировка.
    Trace,
    /// Отладочные сведения.
    Debug,
    /// Обычные сообщения.
    Info,
    /// Предупреждения.
    Warn,
    /// Ошибки.
    Error,
    /// Неустранимые ошибки.
    Fatal,
    /// Журнал выключен.
    Off,
}

impl Level {
    /// Все уровни, кроме `Off`, от подробного к краткому.
    pub const LEVELS: [Self; 6] = [
        Self::Trace,
        Self::Debug,
        Self::Info,
        Self::Warn,
        Self::Error,
        Self::Fatal,
    ];

    /// Запись уровня для колонки журнала.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Trace => "TRACE",
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
            Self::Fatal => "FATAL",
            Self::Off => "OFF",
        }
    }

    /// Сдвиг уровня на `delta` ступеней с ограничением ряда `Trace..=Fatal`.
    ///
    /// Сдвиг `Off` возвращает `Off`.
    pub fn shift(self, delta: i32) -> Self {
        if self == Self::Off {
            return Self::Off;
        }
        let index = Self::LEVELS
            .iter()
            .position(|level| *level == self)
            .unwrap_or(2) as i32;
        let last = Self::LEVELS.len() as i32 - 1;
        Self::LEVELS[(index + delta).clamp(0, last) as usize]
    }

    /// Уровень `tracing`, соответствующий уровню журнала.
    pub(crate) fn tracing(self) -> Option<tracing::Level> {
        match self {
            Self::Trace => Some(tracing::Level::TRACE),
            Self::Debug => Some(tracing::Level::DEBUG),
            Self::Info => Some(tracing::Level::INFO),
            Self::Warn => Some(tracing::Level::WARN),
            Self::Error | Self::Fatal => Some(tracing::Level::ERROR),
            Self::Off => None,
        }
    }

    /// Уровень журнала по уровню события `tracing`.
    pub(crate) fn from_tracing(level: &tracing::Level) -> Self {
        match *level {
            tracing::Level::TRACE => Self::Trace,
            tracing::Level::DEBUG => Self::Debug,
            tracing::Level::INFO => Self::Info,
            tracing::Level::WARN => Self::Warn,
            tracing::Level::ERROR => Self::Error,
        }
    }
}

impl fmt::Display for Level {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for Level {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.trim().to_ascii_lowercase().as_str() {
            "trace" | "trc" => Ok(Self::Trace),
            "debug" | "dbg" => Ok(Self::Debug),
            "info" | "inf" => Ok(Self::Info),
            "warn" | "warning" | "wrn" => Ok(Self::Warn),
            "error" | "err" => Ok(Self::Error),
            "fatal" | "ftl" => Ok(Self::Fatal),
            "off" => Ok(Self::Off),
            other => Err(format!(
                "unknown log level '{other}'; expected trace, debug, info, warn, error, fatal or off"
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Level;

    #[test]
    fn levels_are_parsed_and_shifted() {
        assert_eq!("WARN".parse::<Level>(), Ok(Level::Warn));
        assert_eq!(Level::Trace.shift(-1), Level::Trace);
        assert_eq!(Level::Trace.shift(1), Level::Debug);
        assert_eq!(Level::Info.shift(-1), Level::Debug);
        assert_eq!(Level::Fatal.shift(10), Level::Fatal);
        assert_eq!(Level::Off.shift(1), Level::Off);
    }
}
