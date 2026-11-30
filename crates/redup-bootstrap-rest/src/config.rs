//! Настройки транскодинга: порт, документ OpenAPI и правила JSON.

use redup_bootstrap_grpc::Exposure;
use redup_config::Config;

/// Транскодинг gRPC в REST. Нет секции — транскодинг выключен.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Config)]
pub struct TranscodingConfig {
    /// Порт HTTP-поверхности транскодинга. Может совпадать с портом REST-инфраструктуры.
    port: u16,
    /// Отдавать документ OpenAPI по `/openapi/{контракт}.json`.
    enable_open_api: bool,
    /// Срезать префикс имени типа у значений enum в JSON.
    remove_enum_prefix: bool,
    /// Раскрытие ошибок на транскодированной поверхности.
    error_exposure: Exposure,
}

impl Default for TranscodingConfig {
    fn default() -> Self {
        Self {
            port: 8081,
            enable_open_api: true,
            remove_enum_prefix: true,
            error_exposure: Exposure::Safe,
        }
    }
}

impl TranscodingConfig {
    /// Порт HTTP-поверхности транскодинга.
    pub fn port(self) -> u16 {
        self.port
    }

    /// Отдавать ли документ OpenAPI.
    pub fn enable_open_api(self) -> bool {
        self.enable_open_api
    }

    /// Срезать ли префикс значения enum.
    pub fn remove_enum_prefix(self) -> bool {
        self.remove_enum_prefix
    }

    /// Раскрытие ошибок на транскодированной поверхности.
    pub fn error_exposure(self) -> Exposure {
        self.error_exposure
    }
}
