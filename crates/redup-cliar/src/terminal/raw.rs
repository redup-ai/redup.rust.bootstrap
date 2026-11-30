//! Признак сырого режима ввода: в нём перевод строки не дополняется возвратом каретки.

use std::sync::atomic::{AtomicBool, Ordering};

static RAW_MODE: AtomicBool = AtomicBool::new(false);

/// Включён ли сырой режим ввода.
pub(crate) fn active() -> bool {
    RAW_MODE.load(Ordering::Relaxed)
}

/// Отметить переход в сырой режим и обратно.
pub(crate) fn set(active: bool) {
    RAW_MODE.store(active, Ordering::Relaxed);
}
