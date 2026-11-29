//! Состояние зависимости на момент чтения.

use crate::dependency_activity::DependencyActivity;
use crate::dependency_state::DependencyState;

/// Состояние зависимости на момент чтения.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencyInfo {
    state: DependencyState,
    activity: DependencyActivity,
    gating: bool,
    last_error: Option<String>,
}

impl DependencyInfo {
    /// Состояние с признаком влияния на фазу модуля и последней ошибкой.
    pub fn new(
        state: DependencyState,
        activity: DependencyActivity,
        gating: bool,
        last_error: Option<String>,
    ) -> Self {
        Self {
            state,
            activity,
            gating,
            last_error,
        }
    }

    /// Доступность соседа и стадия инициализации.
    pub fn state(&self) -> DependencyState {
        self.state
    }

    /// Наблюдается ли зависимость.
    pub fn activity(&self) -> DependencyActivity {
        self.activity
    }

    /// Влияет ли зависимость на фазу модуля с ролью `Critical`.
    pub fn gating(&self) -> bool {
        self.gating
    }

    /// Текст последней ошибки зонда или инициализации, если она была.
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }
}
