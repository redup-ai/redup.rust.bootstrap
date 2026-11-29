//! Чтение наблюдаемой величины.

use std::sync::Arc;

use crate::telemetry::metrics::labels::Labels;

/// Чтение наблюдаемой величины: набор значений с метками на момент выгрузки.
pub type Read = Arc<dyn Fn() -> Vec<(f64, Labels)> + Send + Sync>;
