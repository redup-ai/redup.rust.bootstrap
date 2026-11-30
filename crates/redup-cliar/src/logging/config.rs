//! Настройки строки журнала утилиты.

use super::level::Level;

/// Настройки журнала: граница уровня и колонки строки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogConfig {
    /// Нижняя граница уровня.
    pub level: Level,
    /// Колонка времени процесса, секунды.
    pub process_time: bool,
    /// Колонка местного времени.
    pub time: bool,
    /// Колонка уровня.
    pub level_column: bool,
    /// Колонка имени источника.
    pub logger: bool,
    /// Без цвета.
    pub monochrome: bool,
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            level: Level::Info,
            process_time: false,
            time: false,
            level_column: false,
            logger: false,
            monochrome: false,
        }
    }
}
