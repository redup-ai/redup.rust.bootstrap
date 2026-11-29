//! Политика инициализации зависимости.

use redup_config::Config;

/// Когда выполняется инициализация зависимости.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Config)]
pub(crate) enum InitPolicy {
    /// Один раз, до первого успеха.
    #[default]
    Once,
    /// При каждом восстановлении доступности соседа.
    OnEachReconnect,
}
