//! Учёт исходящей нагрузки: время вызова попадает в нагрузку инстанса.

/// Источник учёта исходящих вызовов: инстанс передаёт сюда свой учёт нагрузки.
pub trait CallLoad: Send + Sync {
    /// Начать отрезок работы. Время засчитывается, когда охранник освобождён.
    fn begin(&self) -> LoadGuard;
}

/// Охранник отрезка исходящей работы. Освобождается при завершении вызова или потока.
#[derive(Default)]
pub struct LoadGuard(
    // Поле не читается: значение нужно только ради освобождения при разрушении охранника.
    #[allow(dead_code)] Option<Box<dyn Send + Sync + 'static>>,
);

impl LoadGuard {
    /// Охранник, освобождающий `value` при своём освобождении.
    pub fn new(value: impl Send + Sync + 'static) -> Self {
        Self(Some(Box::new(value)))
    }

    /// Охранник, который ничего не удерживает.
    pub fn empty() -> Self {
        Self(None)
    }
}

/// Учёт без нагрузки: для утилит и проверок вне инстанса.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoLoad;

impl CallLoad for NoLoad {
    fn begin(&self) -> LoadGuard {
        LoadGuard::empty()
    }
}
