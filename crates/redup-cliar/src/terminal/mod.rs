//! Терминал: возможности, статус-футер, приёмники журнала и тестовый буфер.

mod ansi_backend;
mod backend;
mod capabilities;
mod host;
mod log_sink;
pub(crate) mod raw;
mod sequences;
mod status_footer;
pub mod testing;
#[cfg(test)]
mod tests;

pub use backend::Backend;
pub use capabilities::Capabilities;
pub use host::Terminal;
pub use log_sink::{StreamSink, TerminalSink};
pub use status_footer::StatusFooter;

/// Отметить переход в сырой режим ввода и обратно.
///
/// В сыром режиме перевод строки дополняется возвратом каретки: терминал не делает этого сам.
/// Вызывающий сам включает и выключает режим средствами своего терминального крейта.
pub fn set_raw_mode(active: bool) {
    raw::set(active);
}
