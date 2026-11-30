//! REST-слушатель.

use redup_config::Config;

/// Слушатель инфраструктурных путей: `/readyz`, `/livez`. Нет секции — слушатель выключен.
#[derive(Debug, Clone, PartialEq, Eq, Config)]
pub struct RestConfig {
    /// Адрес, на котором слушатель принимает соединения.
    host: String,
    /// Порт слушателя.
    port: u16,
    /// Предел одновременных HTTP-запросов. Ноль — без предела.
    concurrent_requests_limit: u32,
    /// Порог HTTP-сжатия, в байтах: ответы короче не сжимаются.
    compression_threshold: u64,
}

impl Default for RestConfig {
    fn default() -> Self {
        Self {
            host: "0.0.0.0".to_owned(),
            port: 8080,
            concurrent_requests_limit: 128,
            compression_threshold: 1024,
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

    /// Предел одновременных HTTP-запросов; ноль — без предела.
    pub fn concurrent_requests_limit(&self) -> u32 {
        self.concurrent_requests_limit
    }

    /// Порог HTTP-сжатия, в байтах.
    pub fn compression_threshold(&self) -> u64 {
        self.compression_threshold
    }
}
