//! Состояние зависимости.

use core::fmt;

/// Состояние зависимости. Порядок вариантов — значение метрики `dependency_state`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DependencyState {
    /// Ещё не проверялась.
    Pending,
    /// Выполняется инициализация.
    Initializing,
    /// Сосед доступен.
    Up,
    /// Сосед недоступен.
    Down,
}

impl fmt::Display for DependencyState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Pending => "Pending",
            Self::Initializing => "Initializing",
            Self::Up => "Up",
            Self::Down => "Down",
        };
        f.write_str(name)
    }
}
