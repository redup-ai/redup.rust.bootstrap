//! Ошибка инструментов проверки: временный каталог или сборка инстанса.

use std::fmt;

/// Ошибка тестового инстанса или сервера-подмены.
#[derive(Debug)]
pub enum TestkitError {
    /// Не удалось создать временный каталог или файл конфигурации.
    Io(std::io::Error),
    /// Инстанс не собрался или не запустился.
    Bootstrap(Box<redup_bootstrap::Error>),
}

impl fmt::Display for TestkitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "the testkit file failed: {error}"),
            Self::Bootstrap(error) => write!(formatter, "the test instance failed: {error}"),
        }
    }
}

impl std::error::Error for TestkitError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Bootstrap(error) => Some(error),
        }
    }
}

impl From<std::io::Error> for TestkitError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<redup_bootstrap::Error> for TestkitError {
    fn from(error: redup_bootstrap::Error) -> Self {
        Self::Bootstrap(Box::new(error))
    }
}
