//! Контракт ошибки gRPC: `google.rpc.Status` в `grpc-status-details-bin`.
//!
//! Обработчик возвращает [`tonic::Status`] с кодом и текстом. Платформа дополняет его деталями:
//! [`ErrorInfo`] с причиной, доменом и путём по цепочке служб, [`LocalizedMessage`] как маркером
//! публичности текста и [`DebugInfo`] со стеком. Полноту сведений задаёт режим раскрытия.

use std::collections::HashMap;
use std::fmt;

use redup_config::Config;
use tonic::Status;
use tonic_types::{DebugInfo, ErrorDetail, ErrorInfo, LocalizedMessage, StatusExt};

/// Локаль по умолчанию у текста для пользователя.
pub(crate) const DEFAULT_LOCALE: &str = "ru";

/// Ключ пути по цепочке служб в `ErrorInfo.metadata`.
pub(crate) const PATH_KEY: &str = "path";

/// Бюджет стека в `DebugInfo`, в байтах.
const STACK_BUDGET: usize = 4096;
/// Бюджет текста в `DebugInfo.detail`, в символах.
const DETAIL_BUDGET: usize = 1024;

/// Полнота сведений об ошибке на поверхности.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Config)]
pub enum Exposure {
    /// Отдаётся всё: код, текст, детали, стек.
    #[default]
    Full,
    /// Отдаются код, текст для пользователя и причина; остальное заменяется ссылкой на корреляцию.
    Safe,
}

/// Ошибка обработчика: код gRPC, текст, причина и признак публичности.
///
/// В обработчике её превращает в [`Status`] реализация [`From`]: детали уезжают в
/// `grpc-status-details-bin` сразу, а домен и путь по цепочке дополняет граница запроса.
pub struct Error {
    code: tonic::Code,
    message: String,
    reason: Option<String>,
    public: bool,
    locale: String,
    source: Option<Box<dyn std::error::Error + Send + Sync + 'static>>,
    backtrace: Option<std::backtrace::Backtrace>,
    transit: Option<Status>,
}

impl Error {
    /// Ошибка с кодом `code` и текстом `message`; текст не публичный.
    pub fn new(code: tonic::Code, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            reason: None,
            public: false,
            locale: DEFAULT_LOCALE.to_owned(),
            source: None,
            backtrace: None,
            transit: None,
        }
    }

    /// Ошибка, текст которой можно показать пользователю: попадает в `LocalizedMessage`.
    pub fn public(
        code: tonic::Code,
        reason: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self::new(code, message)
            .with_reason(reason)
            .public_text(Locale::default())
    }

    /// Внутренняя ошибка: код `INTERNAL`, текст источника и стек в `DebugInfo`.
    pub fn internal(source: impl Into<Box<dyn std::error::Error + Send + Sync + 'static>>) -> Self {
        let source = source.into();
        Self {
            code: tonic::Code::Internal,
            message: source.to_string(),
            reason: None,
            public: false,
            locale: DEFAULT_LOCALE.to_owned(),
            source: Some(source),
            backtrace: Some(std::backtrace::Backtrace::capture()),
            transit: None,
        }
    }

    /// Ошибка некорректного аргумента.
    pub fn invalid_argument(message: impl Into<String>) -> Self {
        Self::new(tonic::Code::InvalidArgument, message)
    }

    /// Запрошенного объекта нет.
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(tonic::Code::NotFound, message)
    }

    /// Объект уже существует.
    pub fn already_exists(message: impl Into<String>) -> Self {
        Self::new(tonic::Code::AlreadyExists, message)
    }

    /// Нет прав на действие.
    pub fn permission_denied(message: impl Into<String>) -> Self {
        Self::new(tonic::Code::PermissionDenied, message)
    }

    /// Ресурс исчерпан.
    pub fn resource_exhausted(message: impl Into<String>) -> Self {
        Self::new(tonic::Code::ResourceExhausted, message)
    }

    /// Состояние не позволяет выполнить действие.
    pub fn failed_precondition(message: impl Into<String>) -> Self {
        Self::new(tonic::Code::FailedPrecondition, message)
    }

    /// Сосед недоступен.
    pub fn unavailable(message: impl Into<String>) -> Self {
        Self::new(tonic::Code::Unavailable, message)
    }

    /// Ошибка не восстановлена: код `UNKNOWN`.
    pub fn unknown(message: impl Into<String>) -> Self {
        Self::new(tonic::Code::Unknown, message)
    }

    /// Прикладная причина ошибки: короткий код вида `LIMIT_REACHED`.
    #[must_use]
    pub fn with_reason(mut self, reason: impl Into<String>) -> Self {
        self.reason = Some(reason.into());
        self
    }

    /// Пометить текст публичным и задать локаль.
    #[must_use]
    pub fn public_text(mut self, locale: Locale) -> Self {
        self.public = true;
        self.locale = locale.0;
        self
    }

    /// Ошибка, пришедшая от соседа: исходный [`Status`] сохраняется целиком, чтобы при
    /// перепаковке не потерять детали источника.
    pub fn from_status(status: Status) -> Self {
        Self {
            code: status.code(),
            message: status.message().to_owned(),
            reason: None,
            public: false,
            locale: DEFAULT_LOCALE.to_owned(),
            source: None,
            backtrace: None,
            transit: Some(status),
        }
    }

    /// Код gRPC.
    pub fn code(&self) -> tonic::Code {
        self.code
    }

    /// Текст ошибки.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Прикладная причина, если задана.
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    /// Уезжает ли текст пользователю.
    pub fn is_public(&self) -> bool {
        self.public
    }

    /// Превращает ошибку в [`Status`] с деталями.
    pub fn into_status(mut self) -> Status {
        match self.transit.take() {
            // Детали транзитной ошибки сохраняются; граница запроса допишет путь.
            Some(status) => status,
            None => self.pack(),
        }
    }

    /// Собирает `google.rpc.Status` из частей ошибки.
    fn pack(self) -> Status {
        let mut details: Vec<ErrorDetail> = Vec::with_capacity(3);
        let error_info = ErrorInfo::new(
            self.reason.clone().unwrap_or_default(),
            String::new(),
            HashMap::new(),
        );
        details.push(ErrorDetail::ErrorInfo(error_info));
        if self.public {
            details.push(ErrorDetail::LocalizedMessage(LocalizedMessage::new(
                self.locale.clone(),
                self.message.clone(),
            )));
        }
        if let Some(debug) = self.debug_info() {
            details.push(ErrorDetail::DebugInfo(debug));
        }
        Status::with_error_details_vec(self.code, self.message, details)
    }

    /// Описание отладки: текст цепочки источников и стек, если он записывается.
    fn debug_info(&self) -> Option<DebugInfo> {
        let mut detail = String::new();
        if let Some(source) = &self.source {
            let mut parts = vec![source.to_string()];
            let mut inner = source.source();
            while let Some(cause) = inner {
                parts.push(cause.to_string());
                inner = cause.source();
            }
            detail = parts.join(" <- ");
            if detail.len() > DETAIL_BUDGET {
                detail.truncate(DETAIL_BUDGET);
                detail.push_str("...");
            }
        }
        let mut stack = Vec::new();
        if let Some(backtrace) = &self.backtrace
            && backtrace.status() == std::backtrace::BacktraceStatus::Captured
        {
            let mut budget = STACK_BUDGET;
            for entry in backtrace.to_string().lines() {
                let size = entry.len() + 1;
                if size > budget {
                    stack.push("   ... (stack truncated)".to_owned());
                    break;
                }
                budget -= size;
                stack.push(entry.to_owned());
            }
        }
        if stack.is_empty() && detail.is_empty() {
            None
        } else {
            Some(DebugInfo::new(stack, detail))
        }
    }
}

impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Error")
            .field("code", &self.code)
            .field("message", &self.message)
            .field("reason", &self.reason)
            .field("public", &self.public)
            .field("transit", &self.transit.is_some())
            .finish()
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source
            .as_deref()
            .map(|source| source as &(dyn std::error::Error + 'static))
    }
}

impl From<Error> for Status {
    fn from(error: Error) -> Self {
        error.into_status()
    }
}

/// Локаль текста для пользователя.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Locale(String);

impl Locale {
    /// Локаль по записи BCP-47.
    pub fn new(tag: impl Into<String>) -> Self {
        Self(tag.into())
    }
}

impl Default for Locale {
    fn default() -> Self {
        Self(DEFAULT_LOCALE.to_owned())
    }
}

/// Разобранные детали ошибки — то, что видит клиент и пишет журнал.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Details {
    /// Прикладная причина.
    pub reason: Option<String>,
    /// Служба-источник.
    pub domain: Option<String>,
    /// Путь по цепочке служб от текущей к источнику.
    pub path: Option<String>,
    /// Публичный текст для пользователя.
    pub public_message: Option<String>,
    /// Стек и пояснение отладки.
    pub debug: Option<String>,
}

impl Details {
    /// Есть ли сведения о происхождении ошибки.
    pub fn origin(&self) -> bool {
        self.domain.is_some() || self.path.is_some() || self.reason.is_some()
    }
}

/// Читает детали из [`Status`].
pub fn details(status: &Status) -> Details {
    let mut details = Details::default();
    for detail in status.get_error_details_vec() {
        match detail {
            ErrorDetail::ErrorInfo(info) => {
                if details.reason.is_none() && !info.reason.is_empty() {
                    details.reason = Some(info.reason);
                }
                if details.domain.is_none() && !info.domain.is_empty() {
                    details.domain = Some(info.domain);
                }
                if details.path.is_none() {
                    details.path = info.metadata.get(PATH_KEY).cloned();
                }
            }
            ErrorDetail::LocalizedMessage(message) if details.public_message.is_none() => {
                details.public_message = Some(message.message);
            }
            ErrorDetail::DebugInfo(info) if details.debug.is_none() => {
                let mut text = info.detail;
                for entry in info.stack_entries {
                    text.push('\n');
                    text.push_str(&entry);
                }
                if !text.is_empty() {
                    details.debug = Some(text);
                }
            }
            _ => {}
        }
    }
    details
}

/// Дополняет [`Status`] деталями платформы: домен, путь по цепочке и полнота раскрытия.
///
/// `service` — имя текущей службы; `correlation_id` подставляется в шаблон безопасного текста.
pub fn decorate(
    status: &Status,
    service: &str,
    exposure: Exposure,
    debug_info: bool,
    correlation_id: &str,
) -> Status {
    let mut error_info = status
        .get_details_error_info()
        .unwrap_or_else(|| ErrorInfo::new(String::new(), String::new(), HashMap::new()));
    if error_info.domain.is_empty() {
        error_info.domain = service.to_owned();
    }
    let path = error_info
        .metadata
        .get(PATH_KEY)
        .cloned()
        .unwrap_or_default();
    // Путь копится без дедупликации: повторная служба в цепочке остаётся в ней дважды.
    let path = if path.is_empty() {
        service.to_owned()
    } else {
        format!("{service}/{path}")
    };
    error_info.metadata.insert(PATH_KEY.to_owned(), path);

    let localized = status.get_details_localized_message();
    let debug = status.get_details_debug_info();
    let (message, details) = match exposure {
        Exposure::Full => {
            let mut details = vec![ErrorDetail::ErrorInfo(error_info)];
            if let Some(localized) = localized {
                details.push(ErrorDetail::LocalizedMessage(localized));
            }
            if debug_info && let Some(debug) = debug {
                details.push(ErrorDetail::DebugInfo(debug));
            }
            (status.message().to_owned(), details)
        }
        Exposure::Safe => {
            let text = localized.map_or_else(
                || format!("Internal error. Reference: {correlation_id}."),
                |localized| localized.message,
            );
            let info = ErrorInfo::new(
                status
                    .get_details_error_info()
                    .map_or_else(String::new, |info| info.reason),
                String::new(),
                HashMap::new(),
            );
            let details = vec![
                ErrorDetail::ErrorInfo(info),
                ErrorDetail::LocalizedMessage(LocalizedMessage::new(
                    Locale::default().0,
                    text.clone(),
                )),
            ];
            (text, details)
        }
    };
    let metadata = status.metadata().clone();
    Status::with_error_details_vec_and_metadata(status.code(), message, details, metadata)
}

#[cfg(test)]
mod tests {
    use tonic::Status;
    use tonic_types::StatusExt;

    use super::{Details, Error, Exposure, decorate, details};

    #[test]
    fn internal_error_carries_reason_and_debug() {
        let error = Error::internal("the file is gone");
        let status: Status = error.into();
        assert_eq!(status.code(), tonic::Code::Internal);
        assert_eq!(status.message(), "the file is gone");
        let parsed = details(&status);
        assert_eq!(parsed.reason, None);
        assert!(status.get_details_debug_info().is_some());
    }

    #[test]
    fn public_error_has_localized_message() {
        let error = Error::public(
            tonic::Code::NotFound,
            "DOCUMENT_MISSING",
            "no such document",
        );
        let status: Status = error.into();
        let parsed = details(&status);
        assert_eq!(parsed.reason.as_deref(), Some("DOCUMENT_MISSING"));
        assert_eq!(parsed.public_message.as_deref(), Some("no such document"));
    }

    #[test]
    fn decoration_prepends_the_service_to_the_path() {
        let error = Error::public(tonic::Code::Unavailable, "PEER_DOWN", "peer is down");
        let status = decorate(&error.into(), "api", Exposure::Full, true, "corr");
        let parsed = details(&status);
        assert_eq!(parsed.domain.as_deref(), Some("api"));
        assert_eq!(parsed.path.as_deref(), Some("api"));

        let transit = decorate(&status, "front", Exposure::Full, true, "corr");
        let parsed = details(&transit);
        assert_eq!(parsed.domain.as_deref(), Some("api"));
        assert_eq!(parsed.path.as_deref(), Some("front/api"));
    }

    #[test]
    fn safe_exposure_keeps_the_public_text_and_hides_the_stack() {
        let error = Error::internal("secret details");
        let status = decorate(&error.into(), "api", Exposure::Safe, true, "corr-1");
        assert_eq!(status.message(), "Internal error. Reference: corr-1.");
        let parsed = details(&status);
        assert_eq!(parsed.reason, None);
        assert_eq!(parsed.path, None);
        assert_eq!(parsed.domain, None);
        assert!(parsed.debug.is_none());
        assert_eq!(
            parsed.public_message.as_deref(),
            Some("Internal error. Reference: corr-1.")
        );
    }

    #[test]
    fn safe_exposure_passes_the_public_text_through() {
        let error = Error::public(tonic::Code::InvalidArgument, "BAD_ID", "the id is empty");
        let status = decorate(&error.into(), "api", Exposure::Safe, true, "corr-1");
        assert_eq!(status.message(), "the id is empty");
        let parsed = details(&status);
        assert_eq!(parsed.reason.as_deref(), Some("BAD_ID"));
        assert_eq!(parsed.public_message.as_deref(), Some("the id is empty"));
    }

    #[test]
    fn details_of_a_plain_status_are_empty() {
        assert_eq!(
            details(&Status::new(tonic::Code::Unknown, "boom")),
            Details::default()
        );
    }
}
