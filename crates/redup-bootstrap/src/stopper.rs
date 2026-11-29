//! Требование остановить инстанс.

use crate::halt::{Halt, Stop};

/// Остановщик инстанса: требует остановки с пояснением. Копируется, поэтому подходит для задачи,
/// которая запускает инстанс во владение, и для службы управления.
///
/// Первое требование задаёт причину остановки; дальнейшие ничего не меняют.
#[derive(Clone)]
pub struct Stopper(Halt);

impl Stopper {
    pub(crate) fn new(halt: Halt) -> Self {
        Self(halt)
    }

    /// Требует остановки. Возвращает `false`, если инстанс уже останавливается по другой причине.
    pub fn stop(&self, reason: impl Into<String>) -> bool {
        let stopped = self.0.stop(Stop::Request(reason.into()));
        if stopped {
            tracing::info!("the instance is stopping on request");
        }
        stopped
    }

    /// Требует остановки без дренажа: инстанс отменяет работу модулей и завершается с кодом 0.
    /// Возвращает `false`, если инстанс уже останавливается по другой причине.
    pub fn stop_fast(&self, reason: impl Into<String>) -> bool {
        let stopped = self.0.stop(Stop::RequestFast(reason.into()));
        if stopped {
            tracing::info!("the instance is stopping on request without draining");
        }
        stopped
    }

    /// Требует фатальной остановки: инстанс пишет `Fatal`, не выполняет дренаж, отменяет работу
    /// модулей и завершается с кодом 1. Возвращает `false`, если инстанс уже останавливается по
    /// другой причине.
    pub fn fatal(&self, reason: impl Into<String>) -> bool {
        let reason = reason.into();
        let stopped = self.0.stop(Stop::Fatal(reason.clone()));
        if !stopped {
            tracing::warn!(
                reason,
                "the fatal report is ignored: the instance is already stopping"
            );
        }
        stopped
    }
}
