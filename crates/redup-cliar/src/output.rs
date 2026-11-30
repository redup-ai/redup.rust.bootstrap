//! Приёмник вывода команды: терминал или буфер перехвата.

use std::fmt;
use std::io::{self, Write};
use std::sync::{Arc, Mutex};

use crate::buffer::Buffer;

/// Приёмник текста команды.
///
/// Клонирование разделяет один приёмник. Запись сериализуется замком: строки из разных задач
/// не перемешиваются.
#[derive(Clone)]
pub struct Output {
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
}

impl Output {
    /// Приёмник, пишущий в стандартный вывод.
    pub fn stdout() -> Self {
        Self::new(std::io::stdout())
    }

    /// Приёмник, пишущий в поток ошибок.
    pub fn stderr() -> Self {
        Self::new(std::io::stderr())
    }

    /// Приёмник поверх произвольного писателя.
    pub fn new(writer: impl Write + Send + 'static) -> Self {
        Self {
            writer: Arc::new(Mutex::new(Box::new(writer))),
        }
    }

    /// Приёмник в общий буфер и сам буфер для чтения.
    pub fn buffer() -> (Self, Buffer) {
        let buffer = Buffer::new();
        (Self::new(buffer.clone()), buffer)
    }

    /// Записать текст без перевода строки.
    pub fn write(&self, text: &str) -> io::Result<()> {
        let mut writer = self.lock()?;
        writer.write_all(text.as_bytes())
    }

    /// Записать строку с переводом строки.
    ///
    /// В сыром режиме ввода перевод строки дополняется возвратом каретки: терминал не выполняет
    /// эту замену сам, и строка иначе «съезжает» вправо.
    pub fn line(&self, text: impl AsRef<str>) -> io::Result<()> {
        let mut writer = self.lock()?;
        writer.write_all(text.as_ref().as_bytes())?;
        if crate::terminal::raw::active() {
            writer.write_all(b"\r\n")
        } else {
            writer.write_all(b"\n")
        }
    }

    /// Дописать байты без перевода строки.
    pub fn write_bytes(&self, data: &[u8]) -> io::Result<()> {
        let mut writer = self.lock()?;
        writer.write_all(data)
    }

    /// Сбросить буферы писателя.
    pub fn flush(&self) -> io::Result<()> {
        self.lock()?.flush()
    }

    fn lock(&self) -> io::Result<std::sync::MutexGuard<'_, Box<dyn Write + Send>>> {
        self.writer
            .lock()
            .map_err(|_| io::Error::other("output lock poisoned"))
    }
}

impl fmt::Debug for Output {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Output").finish_non_exhaustive()
    }
}
