//! Реакция на прерывание: первый SIGINT отменяет работу, второй завершает процесс.
//!
//! Логика вынесена из обработчика сигналов и доступна горячим клавишам: в режиме сырого ввода
//! Ctrl+C приходит событием клавиши, а не сигналом.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio_util::sync::CancellationToken;

use crate::exit_code::ExitCode;
use crate::terminal::Terminal;

/// Счётчик прерываний и связанные с ним отмена и терминал.
pub(crate) struct Interrupt {
    count: AtomicUsize,
    cancellation: CancellationToken,
    terminal: Terminal,
}

impl Interrupt {
    /// Новый счётчик прерываний.
    pub(crate) fn new(cancellation: CancellationToken, terminal: Terminal) -> Self {
        Self {
            count: AtomicUsize::new(0),
            cancellation,
            terminal,
        }
    }

    /// Зарегистрировать прерывание; `true` — пора завершаться принудительно.
    pub(crate) fn register(&self) -> bool {
        self.count.fetch_add(1, Ordering::SeqCst) > 0
    }

    /// Обработать прерывание: первый раз отменить, второй — выйти с кодом 130.
    pub(crate) fn trigger(&self) {
        if self.register() {
            self.force_exit();
        }
        self.cancellation.cancel();
        eprintln!("Cancelling... press Ctrl+C again to force exit");
    }

    /// Принудительно завершить процесс, вернув терминал в обычное состояние.
    pub(crate) fn force_exit(&self) -> ! {
        self.terminal.restore();
        ExitCode::Interrupted.exit_process();
    }

    /// Слушать SIGINT и SIGTERM до отмены задачи.
    pub(crate) async fn run(self: Arc<Self>) {
        #[cfg(unix)]
        {
            use tokio::signal::unix::{SignalKind, signal};

            let mut terminate = signal(SignalKind::terminate()).ok();
            loop {
                let stop = async {
                    match terminate.as_mut() {
                        Some(terminate) => {
                            terminate.recv().await;
                        }
                        None => std::future::pending::<()>().await,
                    }
                };
                tokio::select! {
                    result = tokio::signal::ctrl_c() => {
                        if result.is_ok() {
                            self.trigger();
                        }
                    }
                    () = stop => {
                        // SIGTERM — штатная остановка: отменяем работу и ждём команду.
                        self.cancellation.cancel();
                    }
                }
            }
        }
        #[cfg(not(unix))]
        {
            loop {
                if tokio::signal::ctrl_c().await.is_ok() {
                    self.trigger();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio_util::sync::CancellationToken;

    use super::Interrupt;
    use crate::terminal::Terminal;

    #[test]
    fn second_signal_is_force_exit() {
        let cancellation = CancellationToken::new();
        let interrupt = Interrupt::new(cancellation.clone(), Terminal::stdout());
        assert!(!interrupt.register());
        assert!(interrupt.register());
    }
}
