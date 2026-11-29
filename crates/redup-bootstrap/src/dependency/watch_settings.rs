//! Настройки наблюдения за зависимостями модуля.

use std::time::Duration;

use crate::watch_mode::WatchMode;

/// Настройки наблюдения за зависимостями одного модуля: действующий режим по умолчанию, пауза
/// между проверками и предел длительности одной проверки.
///
/// Режим по умолчанию задаётся фабрикой модуля и может быть переопределён для отдельной
/// зависимости ([`crate::dependency::DependencyBuilder::mode`]).
#[derive(Debug, Clone, Copy)]
pub(crate) struct WatchSettings {
    mode: WatchMode,
    pull_delay: Duration,
    timeout: Duration,
}

impl WatchSettings {
    /// Настройки: режим по умолчанию, пауза между проверками и предел длительности проверки.
    pub(crate) fn new(mode: WatchMode, pull_delay: Duration, timeout: Duration) -> Self {
        Self {
            mode,
            pull_delay,
            timeout,
        }
    }

    /// Режим по умолчанию для зависимостей модуля без переопределения.
    pub(crate) fn mode(&self) -> WatchMode {
        self.mode
    }

    /// Пауза между проверками зонда и между повторами инициализации.
    pub(crate) fn pull_delay(&self) -> Duration {
        self.pull_delay
    }

    /// Предел длительности одной проверки зонда.
    pub(crate) fn timeout(&self) -> Duration {
        self.timeout
    }
}
