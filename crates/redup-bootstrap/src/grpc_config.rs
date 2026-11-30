//! Настройки gRPC: слушатель, таймауты, сжатие, раскрытие ошибок и клиенты.

use std::time::Duration;

use redup_bootstrap_client::ClientConfig;
use redup_bootstrap_grpc::{CompressionMode, Exposure};
use redup_bootstrap_rest::TranscodingConfig;
use redup_config::{Config, Report};

/// Настройки gRPC инстанса: слушатель, умолчания вызовов, сжатие, ошибки и клиенты.
///
/// Нет секции — gRPC-слушатель выключен, а клиенты получают умолчания.
#[derive(Debug, Clone, PartialEq, Eq, Config)]
#[config(validate)]
pub struct GrpcConfig {
    /// Адрес, на котором слушатель принимает соединения.
    host: String,
    /// Порт слушателя. Ноль — свободный порт, выбранный операционной системой.
    port: u16,
    /// Таймаут одиночного вызова по умолчанию.
    default_time_out: Duration,
    /// Таймаут потока по умолчанию.
    default_stream_time_out: Duration,
    /// Предел одновременных вызовов одной службы. `~` — без предела. Инфраструктурные службы
    /// предела не знают.
    concurrent_requests_limit: Option<u32>,
    /// Режим сжатия gRPC.
    default_compression: CompressionMode,
    /// Порог сжатия, в байтах: сообщения короче не сжимаются.
    compression_threshold: u64,
    /// Раскрытие ошибок на порту gRPC.
    errors: ErrorConfig,
    /// Транскодинг gRPC в REST. `~` выключает поверхность.
    transcoding: Option<TranscodingConfig>,
    /// Настройки исходящих каналов.
    client: ClientConfig,
}

/// Раскрытие ошибок: режим и включение стека.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Config)]
pub struct ErrorConfig {
    /// Режим раскрытия.
    exposure: Exposure,
    /// Передавать стек в `DebugInfo`.
    debug_info: bool,
}

impl Default for ErrorConfig {
    fn default() -> Self {
        Self {
            exposure: Exposure::default(),
            debug_info: true,
        }
    }
}

impl ErrorConfig {
    /// Режим раскрытия ошибок.
    pub fn exposure(&self) -> Exposure {
        self.exposure
    }

    /// Передавать ли стек.
    pub fn debug_info(&self) -> bool {
        self.debug_info
    }
}

impl Default for GrpcConfig {
    fn default() -> Self {
        Self {
            host: "0.0.0.0".to_owned(),
            port: 4200,
            default_time_out: Duration::from_secs(15),
            default_stream_time_out: Duration::from_secs(15 * 60),
            concurrent_requests_limit: None,
            default_compression: CompressionMode::default(),
            compression_threshold: 1024,
            errors: ErrorConfig::default(),
            transcoding: Some(TranscodingConfig::default()),
            client: ClientConfig::default(),
        }
    }
}

impl GrpcConfig {
    /// Адрес слушателя.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Порт слушателя.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Таймаут одиночного вызова.
    pub fn default_time_out(&self) -> Duration {
        self.default_time_out
    }

    /// Таймаут потока.
    pub fn default_stream_time_out(&self) -> Duration {
        self.default_stream_time_out
    }

    /// Предел одновременных вызовов одной службы.
    pub fn concurrent_requests_limit(&self) -> Option<u32> {
        self.concurrent_requests_limit
    }

    /// Режим сжатия.
    pub fn default_compression(&self) -> CompressionMode {
        self.default_compression
    }

    /// Порог сжатия.
    pub fn compression_threshold(&self) -> u64 {
        self.compression_threshold
    }

    /// Настройки ошибок.
    pub fn errors(&self) -> ErrorConfig {
        self.errors
    }

    /// Настройки транскодинга, если он включён.
    pub fn transcoding(&self) -> Option<TranscodingConfig> {
        self.transcoding
    }

    /// Настройки клиентов.
    pub fn client(&self) -> &ClientConfig {
        &self.client
    }

    fn validate(&self, report: &mut Report) {
        if self.port > 65534 {
            report.error("port", "The listener port must be below 65535.");
        }
        if self.default_time_out.is_zero() {
            report.error("default_time_out", "The call timeout must be positive.");
        }
        if self.default_stream_time_out.is_zero() {
            report.error(
                "default_stream_time_out",
                "The stream timeout must be positive.",
            );
        }
        if self.concurrent_requests_limit == Some(0) {
            report.error(
                "concurrent_requests_limit",
                "The concurrency limit must be positive; use ~ to disable it.",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use redup_config::{Source, load};

    use super::GrpcConfig;

    #[test]
    fn defaults_apply_without_a_section() {
        let config = GrpcConfig::default();
        assert_eq!(config.host(), "0.0.0.0");
        assert_eq!(config.port(), 4200);
        assert_eq!(config.default_time_out().as_secs(), 15);
        assert_eq!(config.default_stream_time_out().as_secs(), 900);
        assert_eq!(config.compression_threshold(), 1024);
        assert!(config.errors().debug_info());
    }

    #[test]
    fn section_is_read_from_the_common_file() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(
            directory.path().join("config.yaml"),
            "grpc:\n\
             \x20 port: 0\n\
             \x20 defaultTimeOut: 3s\n\
             \x20 concurrentRequestsLimit: 8\n\
             \x20 compressionThreshold: 2ki\n\
             \x20 errors:\n\
             \x20   exposure: safe\n\
             \x20   debugInfo: false\n",
        )
        .expect("the configuration file");
        let loaded = load::<GrpcConfig>(&Source::directory(directory.path()))
            .expect("the configuration is accepted");
        let value = loaded.value;
        assert_eq!(value.port(), 0);
        assert_eq!(value.default_time_out().as_secs(), 3);
        assert_eq!(value.concurrent_requests_limit(), Some(8));
        assert_eq!(value.compression_threshold(), 2048);
        assert!(!value.errors().debug_info());
    }

    #[test]
    fn zero_limit_is_rejected() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(
            directory.path().join("config.yaml"),
            "grpc:\n  concurrentRequestsLimit: 0\n",
        )
        .expect("the configuration file");
        let problems = load::<GrpcConfig>(&Source::directory(directory.path()))
            .expect_err("the configuration is rejected");
        assert!(
            problems.to_string().contains("concurrentRequestsLimit"),
            "{problems}"
        );
    }
}
