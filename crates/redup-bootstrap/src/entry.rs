//! Модуль в составе инстанса.

use std::sync::Arc;

use redup_abstractions::Health;

use crate::runtime::Runtime;

/// Зарегистрированный модуль: его связи и то, что он создал при регистрации.
///
/// Записи разделяются с читателями сведений — страницами и метриками, — поэтому владение
/// зависимостями, которое меняется при остановке, вынесено в инстанс.
pub(crate) struct Entry {
    pub(crate) name: &'static str,
    pub(crate) module: Arc<dyn Runtime>,
    pub(crate) health: Option<Health>,
    /// Имя конфигурации, которую модуль читает.
    pub(crate) config: Option<String>,
}
