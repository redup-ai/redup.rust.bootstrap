//! Терминал поверх стандартного вывода.

use std::io::Write as _;

use super::backend::Backend;

/// Терминал стандартного вывода.
///
/// Размер берётся у терминала; если он неизвестен, подставляется 80×24. Запись идёт в стандартный
/// вывод одним вызовом.
pub(crate) struct AnsiBackend;

impl Backend for AnsiBackend {
    fn size(&self) -> (u16, u16) {
        crossterm::terminal::size().unwrap_or((80, 24))
    }

    fn write(&mut self, sequence: &str) {
        let mut stdout = std::io::stdout().lock();
        let _ = stdout.write_all(sequence.as_bytes());
        let _ = stdout.flush();
    }
}
