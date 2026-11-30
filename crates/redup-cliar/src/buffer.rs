//! Буфер вывода: перехват текста команды без терминала.

use std::io::{self, Write};
use std::sync::{Arc, Mutex};

/// Общий буфер байтов, пригодный и как приёмник [`std::io::Write`], и как результат перехвата.
#[derive(Debug, Clone, Default)]
pub struct Buffer {
    bytes: Arc<Mutex<Vec<u8>>>,
}

impl Buffer {
    /// Пустой буфер.
    pub fn new() -> Self {
        Self::default()
    }

    /// Забрать накопленный текст, очистив буфер.
    ///
    /// Неполные последовательности UTF-8 заменяются символом-заменителем.
    pub fn take_string(&self) -> String {
        let bytes = self.take_bytes();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// Забрать накопленные байты, очистив буфер.
    pub fn take_bytes(&self) -> Vec<u8> {
        match self.bytes.lock() {
            Ok(mut bytes) => std::mem::take(&mut *bytes),
            Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
        }
    }

    /// Пуст ли буфер.
    pub fn is_empty(&self) -> bool {
        match self.bytes.lock() {
            Ok(bytes) => bytes.is_empty(),
            Err(poisoned) => poisoned.into_inner().is_empty(),
        }
    }
}

impl Write for Buffer {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        match self.bytes.lock() {
            Ok(mut bytes) => {
                bytes.extend_from_slice(data);
                Ok(data.len())
            }
            Err(_) => Err(io::Error::other("output buffer lock poisoned")),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
