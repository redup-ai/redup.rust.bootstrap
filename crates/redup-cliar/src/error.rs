//! Ошибка выполнения команды и её код выхода.

use std::fmt;

use crate::exit_code::ExitCode;

/// Ошибка выполнения команды.
///
/// Ошибка пользователя — неверные аргументы, отсутствующий файл, отказ службы — даёт код 2.
/// Внутренняя ошибка — сбой самой утилиты — код 3. Текст ошибки печатается в поток ошибок или
/// попадает в результат инструмента MCP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Ошибка пользователя или внешней среды.
    User(String),
    /// Внутренняя ошибка утилиты.
    Internal(String),
}

impl Error {
    /// Ошибка пользователя с пояснением.
    pub fn user(message: impl Into<String>) -> Self {
        Self::User(message.into())
    }

    /// Внутренняя ошибка с пояснением.
    pub fn internal(message: impl Into<String>) -> Self {
        Self::Internal(message.into())
    }

    /// Код выхода, соответствующий ошибке.
    pub fn exit_code(&self) -> ExitCode {
        match self {
            Self::User(_) => ExitCode::Usage,
            Self::Internal(_) => ExitCode::Internal,
        }
    }

    /// Текст ошибки без пометки вида.
    pub fn message(&self) -> &str {
        match self {
            Self::User(message) | Self::Internal(message) => message,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.message())
    }
}

impl std::error::Error for Error {}

/// Результат выполнения команды.
pub type Result<T> = std::result::Result<T, Error>;
