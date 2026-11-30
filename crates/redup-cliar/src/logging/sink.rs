//! Приёмник готовых строк журнала.

use super::level::Level;

/// Куда журнал отдаёт готовые строки.
///
/// Строка приходит без перевода строки и уже в цвете, если цвет включён. Приёмник сам решает,
/// куда её писать — в терминал, поток ошибок или буфер.
pub trait LogSink: Send + Sync {
    /// Записать одну строку.
    fn log(&self, level: Level, line: &str);

    /// Сбросить буферы.
    fn flush(&self);
}

/// Приёмник, который ничего не пишет.
#[derive(Debug, Clone, Copy, Default)]
pub struct NullSink;

impl LogSink for NullSink {
    fn log(&self, _level: Level, _line: &str) {}

    fn flush(&self) {}
}
