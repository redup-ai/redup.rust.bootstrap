//! Ручка журнала: смена границы уровня на лету.

use super::config::LogConfig;
use super::global;
use super::level::Level;

/// Ручка журнала утилиты.
///
/// Копий может быть сколько угодно: состояние общее на процесс. Смена уровня действует на все
/// последующие записи, включая горячие клавиши и команду смены настроек.
#[derive(Debug, Clone, Copy, Default)]
pub struct LogHandle;

impl LogHandle {
    /// Ручка действующего журнала.
    pub(crate) fn new() -> Self {
        Self
    }

    /// Текущие настройки.
    pub fn config(&self) -> LogConfig {
        global::get().map_or_else(LogConfig::default, global::Global::config)
    }

    /// Текущая граница уровня.
    pub fn level(&self) -> Level {
        global::get().map_or(Level::Info, global::Global::level)
    }

    /// Задать границу уровня; вернуть `true`, если она изменилась.
    pub fn set_level(&self, level: Level) -> bool {
        let Some(global) = global::get() else {
            return false;
        };
        let previous = global.set_level(level);
        previous != level
    }

    /// Сдвинуть границу уровня на `delta` ступеней; вернуть новый уровень.
    pub fn shift(&self, delta: i32) -> Level {
        let level = self.level().shift(delta);
        self.set_level(level);
        level
    }

    /// Попадает ли уровень в действующую границу.
    pub fn is_enabled(&self, level: Level) -> bool {
        let min = self.level();
        min != Level::Off && level >= min && level != Level::Off
    }
}
