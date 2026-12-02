//! Метрики: реестр инстанса и счётчик метрик для модулей.

mod counter;
mod counter_f64;
mod error;
mod family_collector;
mod gauge;
mod histogram;
mod histogram_constructor;
mod instrument;
mod labels;
mod meter;
mod names;
pub(crate) mod platform;
mod process;
mod read;
mod registry;
#[cfg(test)]
mod tests;

pub use crate::telemetry::metrics::counter::Counter;
pub(crate) use crate::telemetry::metrics::counter_f64::CounterF64;
pub use crate::telemetry::metrics::error::MetricError;
pub use crate::telemetry::metrics::gauge::Gauge;
pub use crate::telemetry::metrics::histogram::Histogram;
pub use crate::telemetry::metrics::labels::Labels;
pub use crate::telemetry::metrics::meter::Meter;
pub use crate::telemetry::metrics::read::Read;
mod unit;

pub(crate) use crate::telemetry::metrics::registry::Registry;
pub use crate::telemetry::metrics::unit::Unit;
