//! Горячие клавиши смены уровня журнала: Ctrl/Shift+↑ — подробнее, Ctrl/Shift+↓ — короче.
//!
//! Слушатель работает только при интерактивном вводе. Стрелки выбраны из-за независимости от
//! раскладки и отсутствия конфликтов с привязками эмуляторов терминала. Ввод переводится в сырой
//! режим, поэтому слушатель не ставится командам, читающим стандартный ввод.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::interrupt::Interrupt;
use crate::logging::{Level, LogHandle};
use crate::terminal::{Capabilities, Terminal, raw};

/// Направление смены уровня: `-1` — подробнее, `+1` — короче, `0` — не наша клавиша.
pub(crate) fn delta(key: KeyEvent) -> i32 {
    let modifier = key.modifiers.contains(KeyModifiers::CONTROL)
        || key.modifiers.contains(KeyModifiers::SHIFT);
    if !modifier {
        return 0;
    }
    match key.code {
        KeyCode::Up => -1,
        KeyCode::Down => 1,
        _ => 0,
    }
}

/// Слушатель горячих клавиш; при уничтожении возвращает терминал в обычный режим.
pub(crate) struct Hotkeys {
    stop: Arc<AtomicBool>,
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        raw::set(false);
        let _ = crossterm::terminal::disable_raw_mode();
    }
}

/// Запустить слушатель, если ввод интерактивен.
pub(crate) fn start(
    log: LogHandle,
    interrupt: Arc<Interrupt>,
    terminal: Terminal,
) -> Option<Hotkeys> {
    if !Capabilities::input_capable() {
        return None;
    }
    crossterm::terminal::enable_raw_mode().ok()?;
    raw::set(true);
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    thread::Builder::new()
        .name("cliar-hotkeys".to_owned())
        .spawn(move || listen(log, interrupt, terminal, thread_stop))
        .ok()?;
    Some(Hotkeys { stop })
}

/// Цикл чтения клавиш.
fn listen(log: LogHandle, interrupt: Arc<Interrupt>, terminal: Terminal, stop: Arc<AtomicBool>) {
    while !stop.load(Ordering::Relaxed) {
        if terminal.is_footer_suspended() {
            thread::sleep(Duration::from_millis(100));
            continue;
        }
        let ready = crossterm::event::poll(Duration::from_millis(100)).unwrap_or(false);
        if !ready {
            continue;
        }
        let Ok(event) = crossterm::event::read() else {
            return;
        };
        let Event::Key(key) = event else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            // В сыром режиме Ctrl+C приходит клавишей, а не сигналом.
            interrupt.trigger();
            continue;
        }
        let direction = delta(key);
        if direction == 0 {
            continue;
        }
        report_level(log.shift(direction));
    }
}

/// Сообщить о смене уровня так, чтобы сообщение было видно на новом уровне.
fn report_level(level: Level) {
    let message = format!(
        "Log level changed to {level:?} (Ctrl/Shift+Up — verbose, Ctrl/Shift+Down — quiet)."
    );
    match level {
        Level::Warn => tracing::warn!("{message}"),
        Level::Error | Level::Fatal => tracing::error!("{message}"),
        _ => tracing::info!("{message}"),
    }
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use super::delta;

    fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    #[test]
    fn modified_arrows_change_level() {
        assert_eq!(delta(key(KeyCode::Up, KeyModifiers::CONTROL)), -1);
        assert_eq!(delta(key(KeyCode::Up, KeyModifiers::SHIFT)), -1);
        assert_eq!(delta(key(KeyCode::Down, KeyModifiers::CONTROL)), 1);
    }

    #[test]
    fn plain_arrows_and_other_keys_are_ignored() {
        assert_eq!(delta(key(KeyCode::Up, KeyModifiers::NONE)), 0);
        assert_eq!(delta(key(KeyCode::Char('a'), KeyModifiers::CONTROL)), 0);
    }
}
