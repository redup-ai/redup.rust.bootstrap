//! Экспорт отрезков в коллектор.

use std::time::Duration;

use opentelemetry::KeyValue;
use opentelemetry::trace::TracerProvider as _;
use opentelemetry_otlp::WithExportConfig as _;
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::trace::{SdkTracer, SdkTracerProvider};
use redup_primitives::Address;
use tracing_opentelemetry::OpenTelemetryLayer;
use tracing_subscriber::Registry;

use crate::error::ModuleError;
use crate::telemetry::service::Service;

/// Имя области инструментирования: видно в коллекторе как источник отрезков.
const SCOPE_NAME: &str = env!("CARGO_PKG_NAME");

/// Тайм-аут одной отправки пакета отрезков: ограничивает и дописывание при остановке.
const EXPORT_TIMEOUT: Duration = Duration::from_secs(5);

/// Экспорт отрезков в коллектор.
///
/// Экспорт идёт по OTLP поверх gRPC открытым текстом. Слой [`Exporter::layer`] ставится в стек
/// подписки журнала; накопленные отрезки дописываются вызовом [`Exporter::shutdown`] при
/// остановке инстанса. Сбой отправки ошибку процесса не порождает.
#[derive(Debug)]
pub(crate) struct Exporter {
    provider: SdkTracerProvider,
}

impl Exporter {
    /// Экспорт в коллектор по адресу `collector`: OTLP по gRPC, открытый текст.
    ///
    /// Ресурс отрезков получает атрибуты `service.name` и `service.version` службы `service` и
    /// `bootstrap.version` — версию платформы.
    ///
    /// # Ошибки
    ///
    /// Ошибка, если вызов сделан вне среды исполнения Tokio (соединение с коллектором обслуживает
    /// её задача), адрес требует шифрования или экспортёр не собрался.
    pub(crate) fn new(collector: &Address, service: &Service) -> Result<Self, ModuleError> {
        if tokio::runtime::Handle::try_current().is_err() {
            return Err("the trace exporter must be created inside the tokio runtime".into());
        }
        if collector.is_tls() {
            return Err(format!(
                "the collector address {collector} requires TLS, which this build does not provide"
            )
            .into());
        }
        let endpoint = format!("http://{}:{}", collector.host(), collector.port());
        let exporter = opentelemetry_otlp::SpanExporter::builder()
            .with_tonic()
            .with_endpoint(endpoint)
            .with_timeout(EXPORT_TIMEOUT)
            .build()
            .map_err(|error| {
                ModuleError::from(format!("the trace exporter failed to be built: {error}"))
            })?;
        let resource = Resource::builder_empty()
            .with_attribute(KeyValue::new("service.name", service.name().to_owned()))
            .with_attribute(KeyValue::new(
                "service.version",
                service.version().to_owned(),
            ))
            .with_attribute(KeyValue::new(
                "bootstrap.version",
                env!("CARGO_PKG_VERSION"),
            ))
            .build();
        let provider = SdkTracerProvider::builder()
            .with_resource(resource)
            .with_batch_exporter(exporter)
            .build();
        Ok(Self { provider })
    }

    /// Слой для стека подписки: отрезки `tracing` уходят в коллектор. Номера потоков и время
    /// занятости не записываются.
    pub(crate) fn layer(&self) -> OpenTelemetryLayer<Registry, SdkTracer> {
        tracing_opentelemetry::layer()
            .with_tracer(self.provider.tracer(SCOPE_NAME))
            .with_threads(false)
            .with_tracked_inactivity(false)
    }

    /// Дописывает накопленные отрезки и останавливает экспорт. Вызывается один раз при остановке
    /// инстанса; ожидание ограничено тайм-аутом отправки. Отрезки, не ушедшие в коллектор,
    /// теряются — ошибка возвращается вызывающему и процесс не останавливает.
    pub(crate) fn shutdown(&self) -> Result<(), ModuleError> {
        self.provider.shutdown().map_err(|error| {
            ModuleError::from(format!("the trace export failed to finish: {error}"))
        })
    }
}
