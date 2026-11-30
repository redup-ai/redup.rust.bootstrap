//! Ошибка генерации: сообщение, диагностики и источник.

use std::error::Error as StdError;
use std::fmt;

use crate::diagnostics::Diagnostic;

/// Генерация контрактов не выполнена.
pub struct Error(Box<ErrorInner>);

struct ErrorInner {
    message: String,
    diagnostics: Vec<Diagnostic>,
    source: Option<Box<dyn StdError + Send + Sync>>,
}

impl Error {
    /// Ошибка с сообщением `message`.
    pub(crate) fn message(message: impl Into<String>) -> Self {
        Self(Box::new(ErrorInner {
            message: message.into(),
            diagnostics: Vec::new(),
            source: None,
        }))
    }

    /// Ошибка с сообщением `message` и источником `source`.
    pub(crate) fn with_source(
        message: impl Into<String>,
        source: impl StdError + Send + Sync + 'static,
    ) -> Self {
        Self(Box::new(ErrorInner {
            message: message.into(),
            diagnostics: Vec::new(),
            source: Some(Box::new(source)),
        }))
    }

    /// Ошибка диагностик контракта.
    pub(crate) fn from_diagnostics(diagnostics: Vec<Diagnostic>) -> Self {
        Self(Box::new(ErrorInner {
            message: "the contract diagnostics contain errors".to_owned(),
            diagnostics,
            source: None,
        }))
    }

    /// Диагностики, из-за которых генерация остановлена.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.0.diagnostics
    }
}

impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Error({self})")?;
        let mut source = self.source();
        while let Some(error) = source {
            write!(f, ": {error}")?;
            source = error.source();
        }
        Ok(())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.diagnostics.is_empty() {
            return f.write_str(&self.0.message);
        }
        write!(f, "{}:", self.0.message)?;
        for diagnostic in &self.0.diagnostics {
            write!(f, "\n  {diagnostic}")?;
        }
        Ok(())
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        self.0
            .source
            .as_deref()
            .map(|source| source as &(dyn StdError + 'static))
    }
}
