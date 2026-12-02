//! Счётчик с дробным приращением: величины, которые растут мелкими долями.

use std::sync::atomic::AtomicU64;

use prometheus_client::metrics::counter::Counter as ClientCounter;
use prometheus_client::metrics::family::Family;

use crate::telemetry::metrics::labels::Labels;

/// Счётчик с плавающей точкой в клиенте Prometheus.
pub(crate) type ClientCounterF64 = ClientCounter<f64, AtomicU64>;

/// Счётчик с дробным приращением: только растёт.
///
/// Нужен там, где шаг величины меньше единицы: время процессора в секундах растёт на единицы
/// микросекунд, и целочисленный счётчик терял бы такие приращения.
#[derive(Debug, Clone)]
pub(crate) struct CounterF64 {
    /// Семейство метрик, общее всем рядам.
    family: Family<Labels, ClientCounterF64>,
    /// Набор меток этого ряда.
    labels: Labels,
}

impl CounterF64 {
    /// Прибавить `value`.
    pub(crate) fn increment(&self, value: f64) {
        self.family.get_or_create(&self.labels).inc_by(value);
    }

    /// Счётчик поверх семейства `family`.
    pub(crate) fn new(family: Family<Labels, ClientCounterF64>) -> Self {
        Self {
            family,
            labels: Labels::new(),
        }
    }
}
