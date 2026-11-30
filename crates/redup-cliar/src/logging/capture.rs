//! Перехват сообщений журнала в задаче: журнал команды попадает в результат инструмента MCP.
//!
//! Перехват привязан к задаче Tokio, а не к потоку: команда может мигрировать между потоками,
//! а её сообщения должны попасть в тот же результат.

use std::future::Future;
use std::sync::{Arc, Mutex};

use super::level::Level;

tokio::task_local! {
    /// Действующий перехват текущей задачи.
    static ACTIVE: Capture;
}

/// Накопленные сообщения журнала.
#[derive(Debug, Clone, Default)]
pub struct Capture {
    lines: Arc<Mutex<Vec<String>>>,
}

impl Capture {
    /// Пустой перехват.
    pub fn new() -> Self {
        Self::default()
    }

    /// Забрать накопленный текст, очистив перехват.
    pub fn take(&self) -> String {
        let lines = match self.lines.lock() {
            Ok(mut lines) => std::mem::take(&mut *lines),
            Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
        };
        if lines.is_empty() {
            return String::new();
        }
        let mut text = lines.join("\n");
        text.push('\n');
        text
    }

    /// Есть ли накопленные сообщения.
    pub fn is_empty(&self) -> bool {
        match self.lines.lock() {
            Ok(lines) => lines.is_empty(),
            Err(poisoned) => poisoned.into_inner().is_empty(),
        }
    }

    fn push(&self, line: &str) {
        match self.lines.lock() {
            Ok(mut lines) => lines.push(line.to_owned()),
            Err(poisoned) => poisoned.into_inner().push(line.to_owned()),
        }
    }
}

/// Выполнить будущее с перехватом журнала в `capture`.
pub async fn scope<F: Future>(capture: Capture, future: F) -> F::Output {
    ACTIVE.scope(capture, future).await
}

/// Дописать строку в действующий перехват, если он есть и уровень не ниже `Info`.
pub(crate) fn push_if_active(level: Level, line: &str) {
    if level < Level::Info {
        return;
    }
    let _ = ACTIVE.try_with(|capture| capture.push(line));
}
