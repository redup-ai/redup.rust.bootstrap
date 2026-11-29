//! Модуль в составе инстанса.

use std::sync::Arc;

use redup_abstractions::Health;

use crate::dependency::Dependencies;
use crate::runtime::Runtime;

/// Зарегистрированный модуль: его связи и то, что он создал при регистрации.
pub(crate) struct Entry {
    pub(crate) name: &'static str,
    pub(crate) module: Arc<dyn Runtime>,
    pub(crate) health: Option<Health>,
    pub(crate) dependencies: Dependencies,
}
