//! Конфигурация платформы.

use redup_config::Config;

use crate::control_config::ControlConfig;
use crate::grpc_config::GrpcConfig;
use crate::memory_config::MemoryConfig;
use crate::rest_config::RestConfig;
use crate::telemetry::{LogsConfig, MetricsConfig, TracingConfig};
use crate::watchers_config::WatchersConfig;

/// Конфигурация платформы: секция `bootstrap` общего файла или файл `Configs/Bootstrap.yaml`.
///
/// Секции `logs`, `metrics` и `tracing` описаны в модуле телеметрии.
#[derive(Debug, Clone, Config)]
pub struct BootstrapConfig {
    /// Наблюдение за зависимостями.
    watchers: WatchersConfig,
    /// Управление инстансом: остановка и защита от нехватки памяти.
    control: ControlConfig,
    /// Память процесса: настройка системного аллокатора.
    memory: MemoryConfig,
    /// REST-слушатель инфраструктурных путей. Нет секции — слушатель выключен.
    rest: Option<RestConfig>,
    /// gRPC-слушатель и клиенты. Нет секции — слушатель выключен, клиенты с умолчаниями.
    grpc: Option<GrpcConfig>,
    /// Журнал службы.
    logs: LogsConfig,
    /// Метрики службы.
    metrics: MetricsConfig,
    /// Трассировка: экспорт отрезков в коллектор.
    tracing: TracingConfig,
}

impl Default for BootstrapConfig {
    fn default() -> Self {
        Self {
            watchers: WatchersConfig::default(),
            control: ControlConfig::default(),
            memory: MemoryConfig::default(),
            rest: Some(RestConfig::default()),
            grpc: None,
            logs: LogsConfig::default(),
            metrics: MetricsConfig::default(),
            tracing: TracingConfig::default(),
        }
    }
}

impl BootstrapConfig {
    /// Наблюдение за зависимостями.
    pub fn watchers(&self) -> WatchersConfig {
        self.watchers
    }

    /// Управление инстансом.
    pub fn control(&self) -> ControlConfig {
        self.control
    }

    /// Память процесса.
    pub fn memory(&self) -> MemoryConfig {
        self.memory
    }

    /// REST-слушатель, если включён.
    pub fn rest(&self) -> Option<&RestConfig> {
        self.rest.as_ref()
    }

    /// gRPC-слушатель, если включён.
    pub fn grpc(&self) -> Option<&GrpcConfig> {
        self.grpc.as_ref()
    }

    /// Журнал службы.
    pub fn logs(&self) -> LogsConfig {
        self.logs
    }

    /// Метрики службы.
    pub fn metrics(&self) -> &MetricsConfig {
        &self.metrics
    }

    /// Трассировка.
    pub fn tracing(&self) -> &TracingConfig {
        &self.tracing
    }
}

#[cfg(test)]
mod tests {
    use redup_bootstrap_grpc::Exposure;
    use redup_config::{Source, load};

    use super::BootstrapConfig;
    use crate::detection::Detection;
    use crate::watch_mode::WatchMode;

    #[test]
    fn defaults_apply_without_a_section() {
        let config = BootstrapConfig::default();
        assert_eq!(config.watchers().mode(), WatchMode::Once);
        assert_eq!(config.control().drain_timeout().as_secs(), 5);
        assert!(config.control().oom().is_none());
        assert_eq!(config.memory().mmap_threshold(), Some(2 * 1024 * 1024));
        let rest = config.rest().expect("the listener is on by default");
        assert_eq!(rest.port(), 8080);
        assert_eq!(rest.concurrent_requests_limit(), 128);
        assert_eq!(rest.compression_threshold(), 1024);
    }

    #[test]
    fn memory_threshold_is_disabled_by_null_in_the_common_file() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(
            directory.path().join("config.yaml"),
            "bootstrap:\n\
             \x20 memory:\n\
             \x20   mmapThreshold: ~\n",
        )
        .expect("the configuration file");
        let source = Source::directory(directory.path());
        let loaded = load::<BootstrapConfig>(&source).expect("the configuration is accepted");
        assert_eq!(loaded.value.memory().mmap_threshold(), None);
    }

    #[test]
    fn transcoding_section_is_read() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(
            directory.path().join("config.yaml"),
            "bootstrap:\n\
             \x20 grpc:\n\
             \x20   host: 127.0.0.1\n\
             \x20   port: 14200\n\
             \x20   transcoding:\n\
             \x20     port: 18081\n\
             \x20     enableOpenApi: false\n\
             \x20     removeEnumPrefix: false\n\
             \x20     errorExposure: full\n",
        )
        .expect("the configuration file");
        let source = Source::directory(directory.path());
        let loaded = load::<BootstrapConfig>(&source).expect("the configuration is accepted");
        let grpc = loaded.value.grpc().expect("the gRPC listener");
        let transcoding = grpc.transcoding().expect("transcoding is on");
        assert_eq!(transcoding.port(), 18081);
        assert!(!transcoding.enable_open_api());
        assert!(!transcoding.remove_enum_prefix());
        assert_eq!(transcoding.error_exposure(), Exposure::Full);
    }

    #[test]
    fn section_is_read_from_the_common_file() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(
            directory.path().join("config.yaml"),
            "bootstrap:\n\
             \x20 watchers:\n\
             \x20   mode: startupThenObserve\n\
             \x20   pullDelay: 3s\n\
             \x20 control:\n\
             \x20   drainTimeout: 12s\n\
             \x20   oom:\n\
             \x20     detection: boundary\n\
             \x20 rest: ~\n",
        )
        .expect("the configuration file");
        let source = Source::directory(directory.path());
        let loaded = load::<BootstrapConfig>(&source).expect("the configuration is accepted");
        let value = loaded.value;
        assert_eq!(value.watchers().mode(), WatchMode::StartupThenObserve);
        assert_eq!(value.watchers().pull_delay().as_secs(), 3);
        assert_eq!(value.control().drain_timeout().as_secs(), 12);
        assert_eq!(
            value.control().oom().expect("oom is on").detection(),
            Detection::Boundary
        );
        assert!(value.rest().is_none());
    }
}
