//! Терминал в память для проверок футера без настоящего tty.
//!
//! Этот тип — часть каркаса, а не приложения: он позволяет проверить кадры футера и не требует
//! управляемого терминала в тестах.

use std::sync::{Arc, Mutex};

use super::backend::Backend;

/// Общее состояние буферного терминала.
#[derive(Debug, Default)]
struct State {
    width: u16,
    height: u16,
    output: String,
}

/// Терминал, записывающий последовательности в буфер.
///
/// Клонирование разделяет буфер и размеры. [`BufferTerminal::drain`] забирает накопленное и
/// очищает буфер.
#[derive(Debug, Clone)]
pub struct BufferTerminal {
    state: Arc<Mutex<State>>,
}

impl BufferTerminal {
    /// Терминал заданного размера.
    pub fn new(width: u16, height: u16) -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                width,
                height,
                output: String::new(),
            })),
        }
    }

    /// Задать размер терминала.
    pub fn set_size(&self, width: u16, height: u16) {
        let mut state = self.lock();
        state.width = width;
        state.height = height;
    }

    /// Забрать накопленный вывод, очистив буфер.
    pub fn drain(&self) -> String {
        let mut state = self.lock();
        std::mem::take(&mut state.output)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        match self.state.lock() {
            Ok(state) => state,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

impl Backend for BufferTerminal {
    fn size(&self) -> (u16, u16) {
        let state = self.lock();
        (state.width, state.height)
    }

    fn write(&mut self, sequence: &str) {
        self.lock().output.push_str(sequence);
    }
}
