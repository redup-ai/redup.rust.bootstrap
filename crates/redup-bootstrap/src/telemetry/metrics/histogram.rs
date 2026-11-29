//! Гистограмма распределения.

use std::sync::Arc;

use prometheus_client::metrics::family::Family;
use prometheus_client::metrics::histogram::Histogram as ClientHistogram;

use crate::telemetry::metrics::error::MetricError;
use crate::telemetry::metrics::histogram_constructor::HistogramConstructor;
use crate::telemetry::metrics::instrument::InstrumentState;
use crate::telemetry::metrics::labels::Labels;

/// Семейство гистограмм с границами корзин из [`HistogramConstructor`].
pub(crate) type ClientHistogramFamily = Family<Labels, ClientHistogram, HistogramConstructor>;

/// Гистограмма распределения.
///
/// Клон — тот же инструмент; `with` даёт привязку к набору меток того же семейства. Привязанный
/// инструмент стоит кэшировать и писать без выделения памяти.
#[derive(Debug, Clone)]
pub struct Histogram {
    /// Состояние семейства, общее всем привязкам.
    state: Arc<InstrumentState<ClientHistogramFamily>>,
    /// Набор меток этой привязки.
    labels: Labels,
}

impl Histogram {
    /// Записать наблюдение.
    pub fn observe(&self, value: f64) {
        self.state.family.get_or_create(&self.labels).observe(value);
    }

    /// Та же гистограмма с метками.
    pub fn with(&self, labels: Labels) -> Result<Self, MetricError> {
        self.state.bind(&labels)?;
        Ok(Self {
            state: self.state.clone(),
            labels,
        })
    }

    /// Гистограмма поверх семейства `family` с именем `name`.
    pub(crate) fn new(name: &str, family: ClientHistogramFamily) -> Self {
        Self {
            state: Arc::new(InstrumentState::new(name.to_owned(), family)),
            labels: Labels::new(),
        }
    }
}
