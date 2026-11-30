//! Проверка прохождения запроса: имя ошибки, заголовки и результат.

use std::collections::BTreeMap;

use tonic::Code;
use tonic::metadata::{KeyAndValueRef, MetadataMap};

use crate::contracts::redup::bootstrap::v1::NetworkRequestResponse;

/// Текст ошибки по умолчанию для проверки прохождения запроса.
const DEFAULT_MESSAGE: &str = "Default message";

/// Итог проверки на узле: ответ и трейлеры, если узел был конечным.
#[derive(Debug, Clone)]
pub struct NetworkOutcome {
    /// Заголовки, дошедшие до конечного узла, и его крайний срок.
    pub response: NetworkRequestResponse,
    /// Трейлеры ответа конечного узла; пусто у промежуточного.
    pub trails: Vec<(String, String)>,
}

/// [`Status`](tonic::Status) по имени ошибки из запроса диагностики.
///
/// Имена — короткие или полные; окончание `Exception` дописывается. Известные имена дают
/// соответствующий код, неизвестное — `INTERNAL` с текстом «тип не найден».
pub fn exception_status(exception_type: &str, message: Option<&str>) -> tonic::Status {
    let mut normalized = exception_type.trim().to_owned();
    if !normalized.ends_with("Exception") {
        normalized.push_str("Exception");
    }
    let short = normalized.rsplit('.').next().unwrap_or(normalized.as_str());
    let code = match short {
        "Exception" | "InvalidOperationException" => Some(Code::Internal),
        "ArgumentException" | "ArgumentNullException" => Some(Code::InvalidArgument),
        "ArgumentOutOfRangeException" | "LimitReachedException" => Some(Code::OutOfRange),
        "OutOfMemoryException" | "ResourceExhaustedException" => Some(Code::ResourceExhausted),
        "DeadlineExceededException" => Some(Code::DeadlineExceeded),
        "OperationCanceledException" | "TaskCanceledException" => Some(Code::Cancelled),
        "KeyNotFoundException" => Some(Code::NotFound),
        "ReadOnlyException" | "UnauthorizedAccessException" => Some(Code::PermissionDenied),
        "AuthenticationException" => Some(Code::Unauthenticated),
        "NotImplementedException" | "NotSupportedException" => Some(Code::Unimplemented),
        "ServiceUnavailableException" | "DependencyNotReadyException" => Some(Code::Unavailable),
        "InvalidDataException" => Some(Code::DataLoss),
        _ => None,
    };
    match code {
        Some(code) => tonic::Status::new(code, message.unwrap_or(DEFAULT_MESSAGE)),
        None => tonic::Status::internal(format!("Type {exception_type} not found.")),
    }
}

/// Заголовки, дошедшие до узла: двоичные значения — шестнадцатеричной строкой.
pub fn request_headers(metadata: &MetadataMap) -> BTreeMap<String, String> {
    let mut headers = BTreeMap::new();
    for entry in metadata.iter() {
        match entry {
            KeyAndValueRef::Ascii(name, value) => {
                headers.insert(
                    name.as_str().to_owned(),
                    value.to_str().unwrap_or_default().to_owned(),
                );
            }
            KeyAndValueRef::Binary(name, value) => {
                let bytes = value.to_bytes().unwrap_or_default();
                let mut text = String::with_capacity(bytes.len() * 2);
                for byte in bytes.iter() {
                    text.push_str(&format!("{byte:02x}"));
                }
                headers.insert(name.as_str().to_owned(), text);
            }
        }
    }
    headers
}

/// Имя кода gRPC заглавными буквами: `INTERNAL`, `DEADLINE_EXCEEDED` и так далее.
pub fn code_name(code: Code) -> &'static str {
    match code {
        Code::Ok => "OK",
        Code::Cancelled => "CANCELLED",
        Code::Unknown => "UNKNOWN",
        Code::InvalidArgument => "INVALID_ARGUMENT",
        Code::DeadlineExceeded => "DEADLINE_EXCEEDED",
        Code::NotFound => "NOT_FOUND",
        Code::AlreadyExists => "ALREADY_EXISTS",
        Code::PermissionDenied => "PERMISSION_DENIED",
        Code::ResourceExhausted => "RESOURCE_EXHAUSTED",
        Code::FailedPrecondition => "FAILED_PRECONDITION",
        Code::Aborted => "ABORTED",
        Code::OutOfRange => "OUT_OF_RANGE",
        Code::Unimplemented => "UNIMPLEMENTED",
        Code::Internal => "INTERNAL",
        Code::Unavailable => "UNAVAILABLE",
        Code::DataLoss => "DATA_LOSS",
        Code::Unauthenticated => "UNAUTHENTICATED",
    }
}

#[cfg(test)]
mod tests {
    use tonic::Code;
    use tonic::metadata::MetadataMap;

    use super::{code_name, exception_status, request_headers};

    #[test]
    fn exception_names_give_codes() {
        assert_eq!(
            exception_status("OutOfMemoryException", None).code(),
            Code::ResourceExhausted
        );
        assert_eq!(
            exception_status("DeadlineExceeded", Some("late")).code(),
            Code::DeadlineExceeded
        );
        assert_eq!(
            exception_status("DeadlineExceeded", Some("late")).message(),
            "late"
        );
        assert_eq!(
            exception_status("System.Exception", None).code(),
            Code::Internal
        );
        assert_eq!(
            exception_status("System.Exception", None).message(),
            "Default message"
        );
        let unknown = exception_status("Broken", None);
        assert_eq!(unknown.code(), Code::Internal);
        assert_eq!(unknown.message(), "Type Broken not found.");
    }

    #[test]
    fn headers_are_strings() {
        let mut metadata = MetadataMap::new();
        metadata.insert("x-trail", "value".parse().expect("a value"));
        metadata.insert_bin(
            "x-binary-bin",
            tonic::metadata::MetadataValue::from_bytes(&[0xde, 0xad]),
        );
        let headers = request_headers(&metadata);
        assert_eq!(headers.get("x-trail").map(String::as_str), Some("value"));
        assert_eq!(
            headers.get("x-binary-bin").map(String::as_str),
            Some("dead")
        );
    }

    #[test]
    fn code_names_are_upper_case() {
        assert_eq!(code_name(Code::DeadlineExceeded), "DEADLINE_EXCEEDED");
        assert_eq!(code_name(Code::Internal), "INTERNAL");
    }
}
