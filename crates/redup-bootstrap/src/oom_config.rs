//! Защита от нехватки памяти.

use redup_config::Config;

use std::time::Duration;

use crate::detection::Detection;

/// Защита от нехватки памяти, которую не исправить (апоптоз): служба превращается в сигнал
/// автоскейлеру памяти.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Config)]
pub struct OomConfig {
    /// Откуда служба узнаёт о нехватке памяти.
    detection: Detection,
    /// Предел остановки модулей перед занятием памяти.
    modules_shutdown_timeout: Duration,
}

impl Default for OomConfig {
    fn default() -> Self {
        Self {
            detection: Detection::Manual,
            modules_shutdown_timeout: Duration::from_secs(15),
        }
    }
}

impl OomConfig {
    /// Откуда служба узнаёт о нехватке памяти.
    #[cfg(test)]
    pub(crate) fn detection(&self) -> Detection {
        self.detection
    }

    /// Предел остановки модулей перед занятием памяти.
    pub fn modules_shutdown_timeout(&self) -> Duration {
        self.modules_shutdown_timeout
    }
}
