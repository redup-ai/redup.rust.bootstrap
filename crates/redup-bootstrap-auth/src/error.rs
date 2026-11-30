//! Ошибка слоя аутентификации при сборке.

use std::fmt;

/// Ошибка настройки аутентификации.
#[derive(Debug)]
pub struct AuthError {
    message: String,
}

impl AuthError {
    /// Ошибка с текстом `message`.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for AuthError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for AuthError {}
