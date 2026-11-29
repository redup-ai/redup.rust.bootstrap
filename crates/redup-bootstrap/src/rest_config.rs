//! REST-слушатель.

use redup_config::Config;

/// Слушатель инфраструктурных путей: `/readyz`, `/livez`. Нет секции — слушатель выключен.
#[derive(Debug, Clone, PartialEq, Eq, Config)]
pub struct RestConfig {
    /// Адрес, на котором слушатель принимает соединения.
    host: String,
    /// Порт слушателя.
    port: u16,
}

impl Default for RestConfig {
    fn default() -> Self {
        Self {
            host: "0.0.0.0".to_owned(),
            port: 8080,
        }
    }
}

impl RestConfig {
    /// Адрес, на котором слушатель принимает соединения.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Порт слушателя.
    pub fn port(&self) -> u16 {
        self.port
    }
}
