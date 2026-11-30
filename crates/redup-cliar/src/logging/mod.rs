//! Журнал утилиты: колонки, цвет, граница уровня и перехват в задаче.
//!
//! Журнал утилиты не связан с журналом службы: у утилиты свой набор колонок и своё управление
//! уровнем. Записи идут через `tracing`, поэтому команды и библиотеки пользуются обычными
//! макросами `tracing::info!`, `tracing::warn!` и т.п.

mod capture;
mod config;
mod fields;
mod format;
mod global;
mod handle;
mod layer;
mod level;
mod sink;

use std::sync::Arc;

pub use capture::{Capture, scope as capture_scope};
pub use config::LogConfig;
pub use handle::LogHandle;
pub use level::Level;
pub use sink::{LogSink, NullSink};

/// Установить журнал утилиты и задать настройки с приёмником.
pub(crate) fn configure(config: LogConfig, sink: Arc<dyn LogSink>) {
    let global = global::install();
    global.set_config(config);
    global.set_sink(sink);
}

/// Установить журнал с заданным приёмником — только для проверок.
#[doc(hidden)]
pub fn install_for_test(config: LogConfig, sink: Arc<dyn LogSink>) {
    configure(config, sink);
}

/// Сбросить буферы действующего приёмника журнала.
pub(crate) fn flush() {
    if let Some(global) = global::get() {
        global.sink().flush();
    }
}
