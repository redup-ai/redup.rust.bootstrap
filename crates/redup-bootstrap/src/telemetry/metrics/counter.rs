//! Счётчик: только растёт.

use std::sync::Arc;

use prometheus_client::metrics::counter::Counter as ClientCounter;
use prometheus_client::metrics::family::Family;

use crate::telemetry::metrics::error::MetricError;
use crate::telemetry::metrics::instrument::InstrumentState;
use crate::telemetry::metrics::labels::Labels;

/// Счётчик: только растёт.
///
/// Клон — тот же инструмент; `with` даёт привязку к набору меток того же семейства. Привязанный
/// инструмент стоит кэшировать и писать без выделения памяти.
#[derive(Debug, Clone)]
pub struct Counter {
    /// Состояние семейства, общее всем привязкам.
    state: Arc<InstrumentState<Family<Labels, ClientCounter>>>,
    /// Набор меток этой привязки.
    labels: Labels,
}

impl Counter {
    /// Прибавить `value`.
    pub fn increment(&self, value: u64) {
        self.state.family.get_or_create(&self.labels).inc_by(value);
    }

    /// Тот же счётчик с метками.
    pub fn with(&self, labels: Labels) -> Result<Self, MetricError> {
        self.state.bind(&labels)?;
        Ok(Self {
            state: self.state.clone(),
            labels,
        })
    }

    /// Счётчик поверх семейства `family` с именем `name`.
    pub(crate) fn new(name: &str, family: Family<Labels, ClientCounter>) -> Self {
        Self {
            state: Arc::new(InstrumentState::new(name.to_owned(), family)),
            labels: Labels::new(),
        }
    }
}
