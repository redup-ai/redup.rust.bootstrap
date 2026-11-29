//! Конструктор гистограмм семейства.

use std::sync::Arc;

use prometheus_client::metrics::family::MetricConstructor;
use prometheus_client::metrics::histogram::Histogram as ClientHistogram;

/// Конструктор гистограмм семейства: задаёт границы корзин каждой новой гистограмме.
#[derive(Debug, Clone)]
pub(crate) struct HistogramConstructor {
    /// Границы корзин; `None` — корзины клиента Prometheus: один ряд с границей `+Inf`.
    buckets: Option<Arc<Vec<f64>>>,
}

impl HistogramConstructor {
    /// Конструктор по границам `buckets`; `None` оставляет корзины клиента Prometheus.
    pub(crate) fn new(buckets: Option<Vec<f64>>) -> Self {
        Self {
            buckets: buckets.map(Arc::new),
        }
    }
}

impl MetricConstructor<ClientHistogram> for HistogramConstructor {
    fn new_metric(&self) -> ClientHistogram {
        match self.buckets.as_ref() {
            Some(buckets) => ClientHistogram::new(buckets.iter().copied()),
            None => ClientHistogram::new([]),
        }
    }
}
