//! Уровень журнала как аргумент командной строки.

use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::LogLevel;

/// Уровень журнала, задаваемый в командной строке.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum, schemars::JsonSchema)]
#[value(rename_all = "camelCase")]
#[schemars(rename_all = "camelCase")]
pub(crate) enum Level {
    /// Уровень не меняется.
    Unspecified,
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
}

impl Level {
    /// Значение контракта.
    pub(crate) fn proto(self) -> LogLevel {
        match self {
            Self::Unspecified => LogLevel::Unspecified,
            Self::Trace => LogLevel::Trace,
            Self::Debug => LogLevel::Debug,
            Self::Info => LogLevel::Info,
            Self::Warn => LogLevel::Warn,
            Self::Error => LogLevel::Error,
            Self::Fatal => LogLevel::Fatal,
        }
    }
}
