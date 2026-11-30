//! Ошибка сборки шлюза MCP.

use std::fmt;

/// Ошибка запуска шлюза: каталог, дескрипторы, схема или маршруты.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpError {
    message: String,
}

impl McpError {
    /// Ошибка с текстом `message`.
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    /// Текст ошибки.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for McpError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for McpError {}
