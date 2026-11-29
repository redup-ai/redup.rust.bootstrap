//! Итог пробы: HTTP-код и текст тела.

use axum::http::StatusCode;
use redup_abstractions::Phase;

/// Результат пробы: код ответа и точный текст тела.
///
/// Тексты тел — часть внешнего контракта проб: `Success`, `Failed`, `Not found`;
/// в конце тела перевода строки нет.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ProbeOutcome {
    status: StatusCode,
    body: &'static str,
}

impl ProbeOutcome {
    /// Готовность: только `Serving` считается готовым.
    pub(crate) fn for_readiness(phase: Phase) -> Self {
        match phase {
            Phase::Serving => Self::success(),
            _ => Self::failed(),
        }
    }

    /// Живость: падает только `Failed` — неготовность и рестарт не повод
    /// перезапускать процесс.
    pub(crate) fn for_liveness(phase: Phase) -> Self {
        match phase {
            Phase::Failed => Self::failed(),
            _ => Self::success(),
        }
    }

    /// Модуль или путь не найден.
    pub(crate) fn not_found() -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            body: "Not found",
        }
    }

    /// `200 Success`.
    fn success() -> Self {
        Self {
            status: StatusCode::OK,
            body: "Success",
        }
    }

    /// `503 Failed`.
    fn failed() -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            body: "Failed",
        }
    }

    /// HTTP-код ответа.
    pub(crate) fn status(self) -> StatusCode {
        self.status
    }

    /// Точное тело ответа без завершающего перевода строки.
    pub(crate) fn body(self) -> &'static str {
        self.body
    }
}
