//! Хост терминала: выдача статус-футера, общий замок отрисовки и восстановление.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::ansi_backend::AnsiBackend;
use super::backend::Backend;
use super::capabilities::Capabilities;
use super::status_footer::{DEFAULT_PERIOD, Provider, State, StatusFooter, lock};
use crate::error::{Error, Result};

/// Хост терминальных возможностей.
///
/// Клонирование разделяет состояние. Одновременно может существовать только один футер; повторная
/// выдача возвращает ошибку.
#[derive(Clone)]
pub struct Terminal {
    state: Arc<Mutex<State>>,
    footer_available: Arc<AtomicBool>,
}

impl Terminal {
    /// Терминал стандартного вывода с автоопределением возможностей.
    pub fn stdout() -> Self {
        Self::with_backend(AnsiBackend, Capabilities::footer_capable())
    }

    /// Терминал поверх заданного приёмника.
    pub fn with_backend(backend: impl Backend + 'static, footer_available: bool) -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                backend: Box::new(backend),
                monochrome: false,
                active: None,
            })),
            footer_available: Arc::new(AtomicBool::new(footer_available)),
        }
    }

    /// Терминал в память и его буфер — для проверок.
    pub fn buffer(
        width: u16,
        height: u16,
        footer_available: bool,
    ) -> (Self, super::testing::BufferTerminal) {
        let buffer = super::testing::BufferTerminal::new(width, height);
        let terminal = Self::with_backend(buffer.clone(), footer_available);
        (terminal, buffer)
    }

    /// Будет ли футер реально отображаться.
    pub fn is_footer_available(&self) -> bool {
        self.footer_available.load(Ordering::Relaxed)
    }

    /// Запретить или разрешить футер: в режиме протокола нижние строки заняты смыслом протокола.
    pub fn set_footer_available(&self, available: bool) {
        self.footer_available.store(available, Ordering::Relaxed);
    }

    /// Приостановлен ли действующий футер: на это время ввод не перехватывается.
    pub fn is_footer_suspended(&self) -> bool {
        lock(&self.state)
            .active
            .as_ref()
            .is_some_and(|active| active.suspended)
    }

    /// Включить или выключить режим без цвета для содержимого футера.
    pub fn set_monochrome(&self, monochrome: bool) {
        lock(&self.state).set_monochrome(monochrome);
    }

    /// Закрепить футер в нижних строках.
    ///
    /// # Ошибки
    ///
    /// Нулевое число строк или уже занятый футер — ошибка.
    pub fn acquire_footer(
        &self,
        lines: usize,
        provider: impl Fn() -> Vec<String> + Send + Sync + 'static,
    ) -> Result<StatusFooter> {
        self.acquire_arc(lines, Arc::new(provider), DEFAULT_PERIOD)
    }

    /// Закрепить футер с заданным периодом перерисовки.
    pub fn acquire_footer_with_period(
        &self,
        lines: usize,
        provider: impl Fn() -> Vec<String> + Send + Sync + 'static,
        period: Duration,
    ) -> Result<StatusFooter> {
        self.acquire_arc(lines, Arc::new(provider), period)
    }

    /// Закрепить футер с готовым поставщиком.
    fn acquire_arc(
        &self,
        lines: usize,
        provider: Provider,
        period: Duration,
    ) -> Result<StatusFooter> {
        if lines == 0 {
            return Err(Error::internal("status footer needs at least one line"));
        }
        if !self.is_footer_available() {
            return Ok(StatusFooter::new(
                Arc::clone(&self.state),
                next_id(),
                false,
                lines,
                provider,
                period,
            ));
        }
        let id = next_id();
        {
            let mut guard = lock(&self.state);
            if guard.active.is_some() {
                return Err(Error::internal(
                    "status footer is already acquired; dispose the previous one first",
                ));
            }
            guard.active = Some(super::status_footer::Active {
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
        }
        Ok(StatusFooter::from_active(
            Arc::clone(&self.state),
            id,
            period,
        ))
    }

    /// Аварийное восстановление терминала: снять действующий футер.
    pub fn restore(&self) {
        let mut guard = lock(&self.state);
        if guard.active.is_some() {
            guard.deactivate();
            guard.active = None;
        }
    }

    /// Написать строку выше футера, не ломая кадр.
    pub fn write_above_footer(&self, text: &str) {
        lock(&self.state).write_above_footer(text);
    }

    /// Записать последовательность напрямую, без учёта футера.
    pub fn write_raw(&self, text: &str) {
        lock(&self.state).backend.write(text);
    }

    /// Размер терминала.
    pub fn size(&self) -> (u16, u16) {
        lock(&self.state).size()
    }
}

impl Default for Terminal {
    fn default() -> Self {
        Self::stdout()
    }
}

/// Следующий номер владельца футера.
fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
