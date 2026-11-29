//! Управление инстансом.

use redup_config::Config;

use std::time::Duration;

use crate::oom_config::OomConfig;

/// Управление инстансом: остановка и защита от нехватки памяти.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Config)]
pub struct ControlConfig {
    /// Сколько времени даётся модулям на завершение текущей работы при остановке.
    drain_timeout: Duration,
    /// Защита от нехватки памяти. Нет секции — защита выключена.
    oom: Option<OomConfig>,
}

impl Default for ControlConfig {
    fn default() -> Self {
        Self {
            drain_timeout: Duration::from_secs(5),
            oom: None,
        }
    }
}

impl ControlConfig {
    /// Предел дренажа при остановке.
    pub fn drain_timeout(&self) -> Duration {
        self.drain_timeout
    }

    /// Защита от нехватки памяти, если включена.
    pub fn oom(&self) -> Option<OomConfig> {
        self.oom
    }
}
