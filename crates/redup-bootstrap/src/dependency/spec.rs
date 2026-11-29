//! Описание зависимости, накопленное построителем.

use std::sync::Arc;

use redup_abstractions::Probe;

use crate::dependency::init::Init;
use crate::watch_mode::WatchMode;

/// Описание зависимости: имя, зонд, инициализация и переопределение режима наблюдения.
pub(crate) struct DependencySpec {
    /// Имя зависимости в модуле.
    pub name: String,
    /// Зонд, если задан.
    pub probe: Option<Arc<dyn Probe>>,
    /// Инициализация, если задана.
    pub init: Option<Init>,
    /// Переопределение режима наблюдения; `None` — режим по умолчанию из настроек модуля.
    pub mode: Option<WatchMode>,
}
