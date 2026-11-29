//! Величина, которую платформа или модуль выставляет сам.

use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use prometheus_client::metrics::family::Family;
use prometheus_client::metrics::gauge::Gauge as ClientGauge;

use crate::telemetry::metrics::error::MetricError;
use crate::telemetry::metrics::instrument::InstrumentState;
use crate::telemetry::metrics::labels::Labels;

/// Выставляемая величина с плавающей точкой в клиенте Prometheus.
pub(crate) type ClientGaugeF64 = ClientGauge<f64, AtomicU64>;

/// Величина, которую платформа или модуль выставляет сам.
///
/// Клон — тот же инструмент; `with` даёт привязку к набору меток того же семейства. Привязанный
/// инструмент стоит кэшировать и писать без выделения памяти.
#[derive(Debug, Clone)]
pub struct Gauge {
    /// Состояние семейства, общее всем привязкам.
    state: Arc<InstrumentState<Family<Labels, ClientGaugeF64>>>,
    /// Набор меток этой привязки.
    labels: Labels,
}

impl Gauge {
    /// Задать значение.
    pub fn set(&self, value: f64) {
        self.state.family.get_or_create(&self.labels).set(value);
    }

    /// Та же величина с метками.
    pub fn with(&self, labels: Labels) -> Result<Self, MetricError> {
        self.state.bind(&labels)?;
        Ok(Self {
            state: self.state.clone(),
            labels,
        })
    }

    /// Величина поверх семейства `family` с именем `name`.
    pub(crate) fn new(name: &str, family: Family<Labels, ClientGaugeF64>) -> Self {
        Self {
            state: Arc::new(InstrumentState::new(name.to_owned(), family)),
            labels: Labels::new(),
        }
    }
}
