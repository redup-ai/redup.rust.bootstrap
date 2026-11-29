//! Запись события уровня `Fatal`.

/// Записывает событие уровня `Fatal`: те же аргументы, что у `tracing::error!`, плюс маркер
/// `fatal = true` — журнал поднимает уровень события до `Fatal`.
///
/// Формы вызова: `fatal!("Out of memory")` и `fatal!(reason = "MEMORY", "Cannot continue")`.
macro_rules! fatal {
    (target: $target:expr, $($arg:tt)*) => {
        ::tracing::error!(target: $target, fatal = true, $($arg)*)
    };
    ($($arg:tt)*) => {
        ::tracing::error!(fatal = true, $($arg)*)
    };
}

pub(crate) use fatal;
