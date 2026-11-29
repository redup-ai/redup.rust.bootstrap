//! Снимок состояния инстанса.

use redup_abstractions::Phase;

/// Модуль в снимке состояния: имя и фаза.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleSnapshot {
    name: &'static str,
    phase: Phase,
}

impl ModuleSnapshot {
    pub(crate) fn new(name: &'static str, phase: Phase) -> Self {
        Self { name, phase }
    }

    /// Имя модуля.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// Фаза модуля с учётом его зависимостей.
    pub fn phase(&self) -> Phase {
        self.phase
    }
}

/// Состояние инстанса на момент чтения: readiness, liveness и фазы модулей в порядке сборки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    readiness: Phase,
    liveness: Phase,
    modules: Vec<ModuleSnapshot>,
}

impl Snapshot {
    pub(crate) fn new(readiness: Phase, liveness: Phase, modules: Vec<ModuleSnapshot>) -> Self {
        Self {
            readiness,
            liveness,
            modules,
        }
    }

    /// Все модули работают, в том числе с проблемами. Вне работы инстанса — `NotServing`.
    pub fn readiness(&self) -> Phase {
        self.readiness
    }

    /// Не `Failed`, пока ни один модуль не в `Failed`.
    pub fn liveness(&self) -> Phase {
        self.liveness
    }

    /// Модули в порядке сборки.
    pub fn modules(&self) -> &[ModuleSnapshot] {
        &self.modules
    }
}
