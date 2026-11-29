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
}
