//! Экспорт отрезков трассировки в коллектор по OTLP (возможность `otlp`).
//!
//! Отрезки создаёт журнал (`tracing`) на границах запросов. Слой [`Exporter::layer`] стоит в стеке
//! подписки вместе со слоем журнала, а накопленное дописывается вызовом [`Exporter::shutdown`]
//! при остановке инстанса. Экспорт идёт открытым текстом по gRPC.

mod exporter;
mod parent;
mod request;
#[cfg(test)]
mod tests;

pub(crate) use crate::telemetry::otlp::exporter::Exporter;
pub(crate) use crate::telemetry::otlp::request::open;
