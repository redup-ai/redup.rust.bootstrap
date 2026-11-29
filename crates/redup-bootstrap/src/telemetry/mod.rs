//! Телеметрия: журнал, метрики, нагрузка и трассировка.
//!
//! Телеметрия принадлежит инстансу: модули получают от строителя счётчик метрик и учёт нагрузки,
//! а журнал платформа ставит сама при сборке. Глобального состояния, кроме подписки журнала, нет.
//! Отрезки трассировки уходят в коллектор, если у крейта включена возможность `otlp` и в секции
//! `bootstrap.tracing` задан адрес коллектора.

mod buckets_by_unit;
mod histogram_config;
pub(crate) mod journal;
pub(crate) mod level;
pub(crate) mod load;
mod load_weights;
pub(crate) mod logs_config;
pub(crate) mod metrics;
mod metrics_config;
#[cfg(feature = "otlp")]
mod otlp;
pub(crate) mod pages;
pub(crate) mod request;
pub(crate) mod service;
pub(crate) mod template;
mod traceparent;
mod tracing_config;

pub use crate::telemetry::buckets_by_unit::BucketsByUnit;
pub use crate::telemetry::histogram_config::HistogramConfig;
pub use crate::telemetry::journal::{Capture, LogMessage, Logging};
pub use crate::telemetry::level::Level;
pub use crate::telemetry::load::{Average, Load, LoadKind, Work};
pub use crate::telemetry::load_weights::LoadWeights;
pub use crate::telemetry::logs_config::LogsConfig;
pub use crate::telemetry::metrics::Unit;
pub use crate::telemetry::metrics::{Counter, Gauge, Histogram, Labels, Meter, MetricError, Read};
pub use crate::telemetry::metrics_config::MetricsConfig;
pub use crate::telemetry::service::Service;
pub use crate::telemetry::template::Template;
pub use crate::telemetry::tracing_config::TracingConfig;

use std::sync::Arc;
use std::time::Duration;

use tracing_subscriber::layer::SubscriberExt;

use crate::bootstrap_config::BootstrapConfig;
use crate::error::Error;
use crate::telemetry::journal::{Journal, Output, set_panic_hook, system_clock};
use crate::telemetry::metrics::Registry;
use crate::telemetry::metrics::platform::{DependencyMetric, Platform};

/// Телеметрия инстанса. Заводится один раз при сборке и делится с читателями сведений.
pub(crate) struct Telemetry {
    registry: Arc<Registry>,
    platform: Platform,
    meter: Meter,
    load: Load,
    logging: Logging,
    /// Экспорт отрезков трассировки — если задан коллектор.
    #[cfg(feature = "otlp")]
    exporter: Option<otlp::Exporter>,
}

impl Telemetry {
    /// Заводит телеметрию службы `service` по конфигурации платформы: ставит журнал, регистрирует
    /// метрики платформы и счётчик метрик для модулей.
    pub(crate) fn install(service: &Service, config: &BootstrapConfig) -> Result<Self, Error> {
        let registry = Arc::new(Registry::new());
        let platform =
            Platform::register(&registry, service, config.metrics()).map_err(|source| {
                Error::Telemetry {
                    action: "register the platform metrics",
                    source: Box::new(source),
                }
            })?;
        let meter = Meter::new(
            Arc::clone(&registry),
            service.metric_prefix(),
            config.metrics().histogram().clone(),
        );
        let journal = Journal::new(
            config.logs(),
            service.clone(),
            Output::Stdout,
            system_clock(),
        );
        let logging = journal.handle();
        #[cfg(feature = "otlp")]
        let exporter = exporter(service, config)?;
        #[cfg(not(feature = "otlp"))]
        reject_collector(config)?;
        #[cfg(feature = "otlp")]
        install_subscriber(journal, exporter.as_ref());
        #[cfg(not(feature = "otlp"))]
        install_subscriber(journal);
        set_panic_hook();
        Ok(Self {
            registry,
            platform,
            meter,
            load: Load::new(),
            logging,
            #[cfg(feature = "otlp")]
            exporter,
        })
    }

    /// Ручка управления журналом.
    pub(crate) fn logging(&self) -> Logging {
        self.logging.clone()
    }

    /// Счётчик метрик для модулей.
    pub(crate) fn meter(&self) -> &Meter {
        &self.meter
    }

    /// Учёт нагрузки.
    pub(crate) fn load(&self) -> Load {
        self.load.clone()
    }

    /// Пересчитывает скользящие средние нагрузки, пока не отменён `token`.
    pub(crate) fn run(
        &self,
        token: tokio_util::sync::CancellationToken,
    ) -> impl Future<Output = ()> + Send {
        self.load.clone().run(token)
    }

    /// Записывает начало входящего gRPC-вызова.
    pub(crate) fn grpc_started(&self, kind: redup_bootstrap_grpc::CallKind) {
        self.platform.grpc_started(kind);
    }

    /// Записывает завершение входящего gRPC-вызова.
    pub(crate) fn grpc_handled(&self, method: &str, code: tonic::Code) {
        self.platform.grpc_handled(method, code);
    }

    /// Записывает длительность запроса к пути инфраструктуры.
    pub(crate) fn rest_call(&self, elapsed: Duration) {
        self.platform.rest_call(elapsed);
    }

    /// Записывает HTTP-запрос слушателя.
    pub(crate) fn http_request(
        &self,
        method: &str,
        status: u16,
        route: &str,
        version: &str,
        elapsed: Duration,
    ) {
        self.platform
            .http_request(method, status, route, version, elapsed);
    }

    /// Текст Prometheus: значения метрик подводятся к состоянию нагрузки, процесса и зависимостей.
    pub(crate) fn render(&self, dependencies: &[DependencyMetric<'_>]) -> String {
        self.platform.refresh(&self.load, dependencies);
        self.registry.render()
    }

    /// Дописывает накопленные отрезки трассировки. Ошибка дописывания попадает в журнал и
    /// остановке не мешает.
    #[cfg(feature = "otlp")]
    pub(crate) fn finish(&self) {
        let Some(exporter) = &self.exporter else {
            return;
        };
        if let Err(error) = exporter.shutdown() {
            tracing::warn!(error = %error, "the traces of the instance may be lost");
        }
    }
}

/// Заводит экспорт отрезков трассировки, если в настройках платформы `config` задан коллектор.
#[cfg(feature = "otlp")]
fn exporter(service: &Service, config: &BootstrapConfig) -> Result<Option<otlp::Exporter>, Error> {
    let Some(collector) = config.tracing().collector() else {
        return Ok(None);
    };
    otlp::Exporter::new(collector, service)
        .map(Some)
        .map_err(|source| Error::Telemetry {
            action: "start the trace export",
            source,
        })
}

/// Сборка без экспорта: заданный в настройках `config` коллектор — ошибка запуска, чтобы
/// отсутствие отрезков не выяснилось уже в работе службы.
#[cfg(not(feature = "otlp"))]
fn reject_collector(config: &BootstrapConfig) -> Result<(), Error> {
    match config.tracing().collector() {
        Some(collector) => Err(Error::Telemetry {
            action: "start the trace export",
            source: format!(
                "the trace collector {collector} is configured, but this build has no trace export"
            )
            .into(),
        }),
        None => Ok(()),
    }
}

/// Ставит подписку журнала. Уже стоящая подписка не заменяется: тогда журнал платформы не
/// действует, а ручка управления им ничего не меняет.
#[cfg(not(feature = "otlp"))]
fn install_subscriber(journal: Journal) {
    let subscriber = tracing_subscriber::registry().with(journal);
    let _ = tracing::subscriber::set_global_default(subscriber);
}

/// Ставит подписку журнала и, если экспорт заведён (`exporter`), слой экспорта отрезков. Уже
/// стоящая подписка не заменяется: тогда журнал платформы не действует, а ручка управления им
/// ничего не меняет.
#[cfg(feature = "otlp")]
fn install_subscriber(journal: Journal, exporter: Option<&otlp::Exporter>) {
    let installed = match exporter {
        Some(exporter) => tracing::subscriber::set_global_default(
            tracing_subscriber::registry()
                .with(exporter.layer())
                .with(journal),
        ),
        None => {
            tracing::subscriber::set_global_default(tracing_subscriber::registry().with(journal))
        }
    };
    let _ = installed;
}
