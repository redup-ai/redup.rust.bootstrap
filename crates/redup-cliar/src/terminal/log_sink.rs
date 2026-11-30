//! Приёмники журнала поверх терминала и потока.

use super::host::Terminal;
use crate::logging::{Level, LogSink};
use crate::output::Output;

/// Приёмник журнала, учитывающий статус-футер: строка пишется выше закреплённых строк.
pub struct TerminalSink {
    terminal: Terminal,
}

impl TerminalSink {
    /// Приёмник поверх терминала.
    pub fn new(terminal: Terminal) -> Self {
        Self { terminal }
    }
}

impl LogSink for TerminalSink {
    fn log(&self, _level: Level, line: &str) {
        self.terminal.write_above_footer(line);
    }

    fn flush(&self) {}
}

/// Приёмник журнала в поток: используется, когда терминал занят протоколом или перенаправлен.
///
/// В режиме MCP журнал идёт в поток ошибок, чтобы стандартный вывод оставался каналом протокола.
pub struct StreamSink {
    output: Output,
}

impl StreamSink {
    /// Приёмник поверх потока.
    pub fn new(output: Output) -> Self {
        Self { output }
    }
}

impl LogSink for StreamSink {
    fn log(&self, _level: Level, line: &str) {
        let _ = self.output.line(line);
    }

    fn flush(&self) {
        let _ = self.output.flush();
    }
}
