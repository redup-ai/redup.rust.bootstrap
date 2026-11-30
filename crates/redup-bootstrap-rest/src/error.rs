//! Ошибки транскодинга: сборка таблицы, коды HTTP и тело ответа.

use std::fmt;

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use redup_bootstrap_grpc::{Exposure, details};
use serde::Serialize;
use serde_json::{Value, json};
use tonic::Code;
use tonic_types::{ErrorDetail, StatusExt as _};

/// Ошибка сборки REST-поверхности: некорректный маршрут или дескриптор.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildError {
    message: String,
}

impl BuildError {
    /// Ошибка с текстом `message`.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    /// Текст ошибки.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for BuildError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for BuildError {}

/// Плоское тело ошибки REST: `{code, status, message, reason}`.
#[derive(Serialize)]
struct FlatBody<'a> {
    code: i32,
    status: &'a str,
    message: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'a str>,
}

/// Ответ на ошибку с учётом границы раскрытия.
pub(crate) fn response(status: &tonic::Status, exposure: Exposure, correlation: &str) -> Response {
    let code = http_status(status.code());
    let parsed = details(status);
    match exposure {
        Exposure::Safe => {
            let message = parsed
                .public_message
                .unwrap_or_else(|| format!("Internal error. Reference: {correlation}."));
            flat(code, status.code(), &message, parsed.reason.as_deref())
        }
        Exposure::Full => {
            let mut body = serde_json::Map::new();
            body.insert("code".to_owned(), json!(status.code() as i32));
            body.insert("message".to_owned(), json!(status.message()));
            let mut list = Vec::new();
            for detail in status.get_error_details_vec() {
                if let Some(value) = detail_json(&detail) {
                    list.push(value);
                }
            }
            if !list.is_empty() {
                body.insert("details".to_owned(), Value::Array(list));
            }
            json_response(code, Value::Object(body))
        }
    }
}

/// Ответ на ошибку, которую обнаружил сам транскодер: текст можно показывать клиенту.
pub(crate) fn client_error(
    http: StatusCode,
    code: Code,
    message: &str,
    correlation: &str,
) -> Response {
    let _ = correlation;
    flat(http, code, message, None)
}

/// Плоское тело ошибки.
pub(crate) fn flat(http: StatusCode, code: Code, message: &str, reason: Option<&str>) -> Response {
    let body = FlatBody {
        code: code as i32,
        status: status_name(code),
        message,
        reason,
    };
    match serde_json::to_vec(&body) {
        Ok(bytes) => (
            http,
            [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
            bytes,
        )
            .into_response(),
        Err(error) => {
            tracing::error!(%error, "the flat error body is not encoded");
            (http, message.to_owned()).into_response()
        }
    }
}

/// Ответ с JSON-телом.
fn json_response(http: StatusCode, value: Value) -> Response {
    match serde_json::to_vec(&value) {
        Ok(bytes) => (
            http,
            [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
            bytes,
        )
            .into_response(),
        Err(error) => {
            tracing::error!(%error, "the error body is not encoded");
            (http, "Internal error").into_response()
        }
    }
}

/// HTTP-статус по коду gRPC.
pub(crate) fn http_status(code: Code) -> StatusCode {
    match code {
        Code::Ok => StatusCode::OK,
        Code::Cancelled => StatusCode::from_u16(499).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        Code::Unknown => StatusCode::INTERNAL_SERVER_ERROR,
        Code::InvalidArgument => StatusCode::BAD_REQUEST,
        Code::DeadlineExceeded => StatusCode::GATEWAY_TIMEOUT,
        Code::NotFound => StatusCode::NOT_FOUND,
        Code::AlreadyExists => StatusCode::CONFLICT,
        Code::PermissionDenied => StatusCode::FORBIDDEN,
        Code::ResourceExhausted => StatusCode::TOO_MANY_REQUESTS,
        Code::FailedPrecondition => StatusCode::BAD_REQUEST,
        Code::Aborted => StatusCode::CONFLICT,
        Code::OutOfRange => StatusCode::BAD_REQUEST,
        Code::Unimplemented => StatusCode::NOT_IMPLEMENTED,
        Code::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        Code::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        Code::DataLoss => StatusCode::INTERNAL_SERVER_ERROR,
        Code::Unauthenticated => StatusCode::UNAUTHORIZED,
    }
}

/// Имя кода gRPC в верхнем регистре.
pub(crate) fn status_name(code: Code) -> &'static str {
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

/// Деталь `google.rpc.Status` в JSON формы proto: с `@type` и camelCase.
fn detail_json(detail: &ErrorDetail) -> Option<Value> {
    match detail {
        ErrorDetail::ErrorInfo(info) => {
            let mut value = json!({
                "@type": "type.googleapis.com/google.rpc.ErrorInfo",
                "reason": info.reason,
                "domain": info.domain,
            });
            if let Some(object) = value.as_object_mut()
                && !info.metadata.is_empty()
            {
                object.insert("metadata".to_owned(), json!(info.metadata));
            }
            Some(value)
        }
        ErrorDetail::LocalizedMessage(message) => Some(json!({
            "@type": "type.googleapis.com/google.rpc.LocalizedMessage",
            "locale": message.locale,
            "message": message.message,
        })),
        ErrorDetail::DebugInfo(info) => Some(json!({
            "@type": "type.googleapis.com/google.rpc.DebugInfo",
            "stackEntries": info.stack_entries,
            "detail": info.detail,
        })),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_follow_the_table() {
        assert_eq!(http_status(Code::NotFound), StatusCode::NOT_FOUND);
        assert_eq!(
            http_status(Code::ResourceExhausted),
            StatusCode::TOO_MANY_REQUESTS
        );
        assert_eq!(
            http_status(Code::Unimplemented),
            StatusCode::NOT_IMPLEMENTED
        );
    }

    #[test]
    fn flat_body_keeps_key_order() {
        let body = FlatBody {
            code: Code::NotFound as i32,
            status: "NOT_FOUND",
            message: "nothing",
            reason: Some("MISSING"),
        };
        assert_eq!(
            serde_json::to_string(&body).unwrap(),
            r#"{"code":5,"status":"NOT_FOUND","message":"nothing","reason":"MISSING"}"#
        );
        let body = FlatBody {
            code: Code::Unknown as i32,
            status: "UNKNOWN",
            message: "nothing",
            reason: None,
        };
        assert_eq!(
            serde_json::to_string(&body).unwrap(),
            r#"{"code":2,"status":"UNKNOWN","message":"nothing"}"#
        );
    }
}
