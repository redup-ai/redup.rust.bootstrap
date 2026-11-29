//! Наблюдение за зависимостями.

use redup_config::Config;

use std::time::Duration;

use crate::watch_mode::WatchMode;

/// Наблюдение за зависимостями: режим по умолчанию, ритм и предел проверки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Config)]
pub struct WatchersConfig {
    /// Режим наблюдения по умолчанию для всех зависимостей.
    mode: WatchMode,
    /// Пауза между проверками соседа и между попытками инициализации.
    pull_delay: Duration,
    /// Предел длительности одной проверки.
    time_out: Duration,
}

impl Default for WatchersConfig {
    fn default() -> Self {
        Self {
            mode: WatchMode::Once,
            pull_delay: Duration::from_secs(10),
            time_out: Duration::from_secs(5),
        }
    }
}

impl WatchersConfig {
    /// Режим наблюдения по умолчанию.
    pub fn mode(&self) -> WatchMode {
        self.mode
    }

    /// Пауза между проверками соседа и между попытками инициализации.
    pub fn pull_delay(&self) -> Duration {
        self.pull_delay
    }

    /// Предел длительности одной проверки.
    pub fn time_out(&self) -> Duration {
        self.time_out
    }
}
