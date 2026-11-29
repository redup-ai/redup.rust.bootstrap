//! Диагностики контракта: код, серьёзность, место и текст.

use std::fmt;

/// Серьёзность диагностики.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Severity {
    /// Генерация останавливается.
    Error,
    /// Контракт собран, замечание печатается предупреждением сборки.
    Warning,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Error => "error",
            Self::Warning => "warning",
        })
    }
}

/// Диагностика контракта.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Diagnostic {
    /// Код вида `SG0101`.
    pub code: &'static str,
    /// Серьёзность.
    pub severity: Severity,
    /// Файл контракта.
    pub file: String,
    /// Сущность: `message Foo`, `field Foo.bar`, `rpc Trial.Call`.
    pub entity: String,
    /// Что не так.
    pub message: String,
}

impl Diagnostic {
    /// Диагностика с кодом `code` и серьёзностью `severity`.
    pub(crate) fn new(
        code: &'static str,
        severity: Severity,
        file: impl Into<String>,
        entity: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code,
            severity,
            file: file.into(),
            entity: entity.into(),
            message: message.into(),
        }
    }

    /// Диагностика-ошибка.
    pub(crate) fn error(
        code: &'static str,
        file: impl Into<String>,
        entity: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self::new(code, Severity::Error, file, entity, message)
    }

    /// Диагностика-предупреждение.
    pub(crate) fn warning(
        code: &'static str,
        file: impl Into<String>,
        entity: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self::new(code, Severity::Warning, file, entity, message)
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {}: {}: {}: {}",
            self.code, self.severity, self.file, self.entity, self.message
        )
    }
}
