//! Статус-футер: закреплённые нижние строки терминала, не участвующие в прокрутке.
//!
//! Футер занимает нижние строки областью прокрутки DECSTBM: логи и вывод команд скроллятся выше,
//! а нижние строки остаются на месте. Перерисовка идёт по таймеру с коалесингом — кадр пишется
//! только при изменении содержимого или после [`StatusFooter::invalidate`].

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::Duration;

use super::backend::Backend;
use super::sequences::{
    CLEAR_LINE, HIDE_CURSOR, RESET_ALL, RESET_SCROLL_REGION, RESTORE_CURSOR, SAVE_CURSOR,
    SHOW_CURSOR, cursor, scroll_region,
};
use crate::ansi;
use crate::error::{Error, Result};

/// Минимум строк, оставляемых под прокрутку логов в тесном терминале.
const MIN_LOG_ROWS: usize = 3;

/// Период перерисовки по умолчанию.
pub(crate) const DEFAULT_PERIOD: Duration = Duration::from_millis(200);

/// Поставщик строк футера сверху вниз.
pub(crate) type Provider = Arc<dyn Fn() -> Vec<String> + Send + Sync>;

/// Состояние терминала: приёмник и действующий футер.
pub(crate) struct State {
    pub(crate) backend: Box<dyn Backend>,
    pub(crate) monochrome: bool,
    pub(crate) active: Option<Active>,
}

/// Действующий футер.
pub(crate) struct Active {
    /// Идентификатор владельца.
    pub(crate) id: u64,
    /// Запрошенное число строк.
    pub(crate) requested: usize,
    /// Фактическое число строк с учётом высоты терминала.
    pub(crate) active_lines: usize,
    /// Ширина на момент установки области.
    pub(crate) width: u16,
    /// Высота на момент установки области.
    pub(crate) height: u16,
    /// Установлена ли область прокрутки.
    pub(crate) region: bool,
    /// Приостановлен ли футер.
    pub(crate) suspended: bool,
    /// Требуется ли перерисовка.
    pub(crate) dirty: bool,
    /// Последний нарисованный кадр.
    pub(crate) last_frame: Vec<String>,
    /// Поставщик содержимого.
    pub(crate) provider: Provider,
}

impl State {
    /// Размер терминала.
    pub(crate) fn size(&self) -> (u16, u16) {
        self.backend.size()
    }

    /// Включить или выключить режим без цвета.
    pub(crate) fn set_monochrome(&mut self, monochrome: bool) {
        if self.monochrome == monochrome {
            return;
        }
        self.monochrome = monochrome;
        if let Some(active) = self.active.as_mut() {
            active.dirty = true;
        }
    }

    /// Установить область прокрутки и нарисовать первый кадр.
    pub(crate) fn activate(&mut self) {
        let (width, height) = self.backend.size();
        let monochrome = self.monochrome;
        let backend = &mut self.backend;
        let Some(active) = self.active.as_mut() else {
            return;
        };
        active.width = width;
        active.height = height;
        active.active_lines = active
            .requested
            .min((height as usize).saturating_sub(MIN_LOG_ROWS));
        if active.active_lines == 0 {
            // Терминал слишком мал — работаем без футера до следующего изменения размера.
            active.region = false;
            return;
        }

        let active_lines = active.active_lines as u16;
        let mut sequence = String::new();
        for _ in 0..active.active_lines {
            sequence.push('\n');
        }
        sequence.push_str(HIDE_CURSOR);
        sequence.push_str(&scroll_region(1, height - active_lines));
        sequence.push_str(&cursor(height - active_lines, 1));
        backend.write(&sequence);

        active.region = true;
        active.dirty = true;
        active.last_frame.clear();
        render(backend, active, monochrome);
    }

    /// Снять область прокрутки и вернуть терминал в обычное состояние.
    pub(crate) fn deactivate(&mut self) {
        let backend = &mut self.backend;
        let Some(active) = self.active.as_mut() else {
            return;
        };
        if !active.region {
            return;
        }
        let active_lines = active.active_lines as u16;
        let mut sequence = String::new();
        for index in 0..active.active_lines {
            sequence.push_str(&cursor(active.height - active_lines + 1 + index as u16, 1));
            sequence.push_str(CLEAR_LINE);
        }
        sequence.push_str(RESET_SCROLL_REGION);
        sequence.push_str(&cursor(active.height - active_lines, 1));
        sequence.push_str(RESET_ALL);
        sequence.push_str(SHOW_CURSOR);
        backend.write(&sequence);
        active.region = false;
        active.last_frame.clear();
    }

    /// Перерисовать при изменении размера или содержимого.
    pub(crate) fn redraw(&mut self) {
        let Some(active) = self.active.as_ref() else {
            return;
        };
        if active.suspended {
            return;
        }
        let (width, height) = self.backend.size();
        if width != active.width || height != active.height {
            self.deactivate();
            self.activate();
            return;
        }
        if active.region {
            let monochrome = self.monochrome;
            let backend = &mut self.backend;
            if let Some(active) = self.active.as_mut() {
                render(backend, active, monochrome);
            }
        }
    }

    /// Написать строку выше футера, не ломая кадр.
    pub(crate) fn write_above_footer(&mut self, text: &str) {
        let Some(active) = self.active.as_ref() else {
            self.backend.write(&format!("{text}\n"));
            return;
        };
        if !active.region || active.suspended {
            self.backend.write(&format!("{text}\n"));
            return;
        }
        let bottom = active.height - active.active_lines as u16;
        let mut sequence = String::new();
        sequence.push_str(&cursor(bottom, 1));
        sequence.push_str(text);
        if super::raw::active() {
            sequence.push_str("\r\n");
        } else {
            sequence.push('\n');
        }
        self.backend.write(&sequence);
    }

    /// Момент изменения размера, при котором действующий футер надо переустановить.
    pub(crate) fn redraw_tick(&mut self) {
        self.redraw();
    }
}

/// Нарисовать кадр, если содержимое изменилось.
fn render(backend: &mut Box<dyn Backend>, active: &mut Active, monochrome: bool) {
    if !active.region {
        return;
    }
    let content = match catch_unwind(AssertUnwindSafe(|| (active.provider)())) {
        Ok(content) => content,
        Err(_) => {
            // Ошибка поставщика не должна ронять утилиту и оставлять терминал в неисправном виде.
            tracing::warn!("status footer content provider failed");
            return;
        }
    };
    let mut lines = Vec::with_capacity(active.active_lines);
    for index in 0..active.active_lines {
        let raw = content.get(index).map_or("", String::as_str);
        let raw = if monochrome {
            ansi::strip(raw)
        } else {
            raw.to_owned()
        };
        lines.push(ansi::truncate_visible(&raw, active.width as usize));
    }
    if !active.dirty && lines == active.last_frame {
        return;
    }
    active.dirty = false;
    active.last_frame.clone_from(&lines);

    let active_lines = active.active_lines as u16;
    let mut sequence = String::new();
    sequence.push_str(SAVE_CURSOR);
    for (index, line) in lines.iter().enumerate() {
        sequence.push_str(&cursor(active.height - active_lines + 1 + index as u16, 1));
        sequence.push_str(line);
        sequence.push_str(RESET_ALL);
        sequence.push_str(CLEAR_LINE);
    }
    sequence.push_str(RESTORE_CURSOR);
    backend.write(&sequence);
}

/// Статус-футер.
///
/// Освобождается при уничтожении: терминал возвращается в обычное состояние. Операции на
/// непригодном терминале ничего не делают, а [`StatusFooter::is_enabled`] возвращает `false`.
pub struct StatusFooter {
    state: Arc<Mutex<State>>,
    id: u64,
    enabled: bool,
    stop: Arc<AtomicBool>,
}

impl StatusFooter {
    /// Создать футер; вызывается хостом.
    pub(crate) fn new(
        state: Arc<Mutex<State>>,
        id: u64,
        enabled: bool,
        lines: usize,
        provider: Provider,
        period: Duration,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        if enabled {
            let mut guard = lock(&state);
            guard.active = Some(Active {
                id,
                requested: lines,
                active_lines: 0,
                width: 0,
                height: 0,
                region: false,
                suspended: false,
                dirty: true,
                last_frame: Vec::new(),
                provider,
            });
            guard.activate();
            drop(guard);
            spawn_timer(Arc::downgrade(&state), Arc::clone(&stop), period);
        }
        Self {
            state,
            id,
            enabled,
            stop,
        }
    }

    /// Футер уже установлен в состояние хоста: остаётся завести таймер и владельца.
    pub(crate) fn from_active(state: Arc<Mutex<State>>, id: u64, period: Duration) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        spawn_timer(Arc::downgrade(&state), Arc::clone(&stop), period);
        Self {
            state,
            id,
            enabled: true,
            stop,
        }
    }

    /// Реально ли футер отображается.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Содержимое изменилось — перерисовать при ближайшей возможности.
    pub fn invalidate(&self) {
        if !self.enabled {
            return;
        }
        let mut guard = lock(&self.state);
        if let Some(active) = guard.active.as_mut() {
            active.dirty = true;
        }
    }

    /// Временно снять футер с восстановлением терминала.
    pub fn suspend(&self) {
        if !self.enabled {
            return;
        }
        let mut guard = lock(&self.state);
        if guard
            .active
            .as_ref()
            .is_some_and(|active| active.id == self.id)
        {
            if let Some(active) = guard.active.as_mut() {
                active.suspended = true;
            }
            guard.deactivate();
        }
    }

    /// Вернуть футер после [`StatusFooter::suspend`].
    pub fn resume(&self) {
        if !self.enabled {
            return;
        }
        let mut guard = lock(&self.state);
        if guard
            .active
            .as_ref()
            .is_some_and(|active| active.id == self.id)
        {
            if let Some(active) = guard.active.as_mut() {
                active.suspended = false;
            }
            guard.activate();
        }
    }

    /// Изменить число закреплённых строк.
    ///
    /// # Ошибки
    ///
    /// Нулевое число строк недопустимо.
    pub fn set_line_count(&self, lines: usize) -> Result<()> {
        if lines == 0 {
            return Err(Error::internal("status footer needs at least one line"));
        }
        if !self.enabled {
            return Ok(());
        }
        let mut guard = lock(&self.state);
        if guard
            .active
            .as_ref()
            .is_some_and(|active| active.id == self.id)
        {
            let suspended = guard.active.as_ref().is_some_and(|active| active.suspended);
            if let Some(active) = guard.active.as_mut() {
                if active.requested == lines {
                    return Ok(());
                }
                active.requested = lines;
            }
            if !suspended {
                guard.deactivate();
                guard.activate();
            }
        }
        Ok(())
    }

    /// Перерисовать кадр сейчас; обычно это делает таймер.
    pub fn redraw(&self) {
        if !self.enabled {
            return;
        }
        let mut guard = lock(&self.state);
        if guard
            .active
            .as_ref()
            .is_some_and(|active| active.id == self.id)
        {
            guard.redraw_tick();
        }
    }
}

impl Drop for StatusFooter {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let mut guard = lock(&self.state);
        if guard
            .active
            .as_ref()
            .is_some_and(|active| active.id == self.id)
        {
            guard.deactivate();
            guard.active = None;
        }
    }
}

/// Замок состояния: ошибка владельца не должна ронять утилиту.
pub(crate) fn lock(state: &Arc<Mutex<State>>) -> std::sync::MutexGuard<'_, State> {
    match state.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// Фоновый тик перерисовки.
fn spawn_timer(state: Weak<Mutex<State>>, stop: Arc<AtomicBool>, period: Duration) {
    thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            thread::sleep(period);
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let Some(state) = state.upgrade() else {
                break;
            };
            let mut guard = lock(&state);
            guard.redraw_tick();
        }
    });
}
