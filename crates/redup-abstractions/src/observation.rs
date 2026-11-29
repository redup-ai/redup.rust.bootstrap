//! Наблюдение зонда.

/// Результат проверки соседа: доступен ли он и какова ошибка, если нет.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    available: bool,
    error: Option<String>,
}

impl Observation {
    /// Сосед ещё не проверялся.
    pub fn unknown() -> Self {
        Self {
            available: false,
            error: None,
        }
    }

    /// Сосед доступен.
    pub fn up() -> Self {
        Self {
            available: true,
            error: None,
        }
    }

    /// Сосед недоступен; `error` поясняет почему — текст на английском.
    pub fn down(error: impl Into<String>) -> Self {
        Self {
            available: false,
            error: Some(error.into()),
        }
    }

    /// Доступен ли сосед.
    pub fn is_available(&self) -> bool {
        self.available
    }

    /// Почему сосед недоступен, если причина известна.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}
