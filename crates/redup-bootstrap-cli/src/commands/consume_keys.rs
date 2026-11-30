//! Клавиши смены уровня в `consume-logs`.

use std::io::IsTerminal;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};

/// Действие клавиши.
pub(crate) enum KeyAction {
    /// Сдвинуть минимальный уровень на указанное число ступеней.
    Level(i32),
    /// Прервать чтение.
    Cancel,
}

/// Слушатель клавиш; при уничтожении возвращает терминал в обычный режим.
pub(crate) struct LogKeys {
    stop: Arc<AtomicBool>,
}

impl Drop for LogKeys {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        redup_cliar::terminal::set_raw_mode(false);
        let _ = crossterm::terminal::disable_raw_mode();
    }
}

/// Запустить слушатель, если ввод интерактивен.
pub(crate) fn start() -> Option<(LogKeys, tokio::sync::mpsc::UnboundedReceiver<KeyAction>)> {
    if !std::io::stdin().is_terminal() {
        return None;
    }
    crossterm::terminal::enable_raw_mode().ok()?;
    redup_cliar::terminal::set_raw_mode(true);
    let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    thread::Builder::new()
        .name("bt-consume-keys".to_owned())
        .spawn(move || listen(sender, thread_stop))
        .ok()?;
    Some((LogKeys { stop }, receiver))
}

/// Цикл чтения клавиш.
fn listen(sender: tokio::sync::mpsc::UnboundedSender<KeyAction>, stop: Arc<AtomicBool>) {
    while !stop.load(Ordering::Relaxed) {
        let ready = crossterm::event::poll(Duration::from_millis(100)).unwrap_or(false);
        if !ready {
            continue;
        }
        let Ok(Event::Key(key)) = crossterm::event::read() else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            let _ = sender.send(KeyAction::Cancel);
            return;
        }
        let delta = match key.code {
            KeyCode::Char('+') | KeyCode::Char('=') => 1,
            KeyCode::Char('-') | KeyCode::Char('_') => -1,
            _ => continue,
        };
        if sender.send(KeyAction::Level(delta)).is_err() {
            return;
        }
    }
}
