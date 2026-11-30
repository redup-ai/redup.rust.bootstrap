//! Вызов инструмента: аргументы, вызов в процессе, безопасная ошибка и метрики.

use std::time::{Duration, Instant};

use http::{Extensions, HeaderMap};
use prost_reflect::{DynamicMessage, SerializeOptions};
use redup_bootstrap_grpc::{CORRELATION_HEADER, CallSurface, InProcessError, details};
use rmcp::model::{CallToolResult, ContentBlock};
use serde_json::{Map, Value};
use tokio_util::sync::CancellationToken;

use crate::arguments;
use crate::conversion;
use crate::gateway::{GatewayState, PublishedTool};
use crate::metrics::Outcome;

/// Правила ответа JSON: имена полей proto, числа без строк, значения по умолчанию на месте.
fn serialize_options() -> SerializeOptions {
    SerializeOptions::new()
        .skip_default_fields(false)
        .stringify_64_bit_integers(false)
        .use_proto_field_name(true)
        .use_enum_numbers(false)
}

/// Выполняет инструмент и возвращает результат протокола MCP.
pub(crate) async fn call(
    state: &GatewayState,
    tool: &PublishedTool,
    arguments: &Map<String, Value>,
    headers: &HeaderMap,
    extensions: &Extensions,
    cancelled: CancellationToken,
) -> CallToolResult {
    let started = Instant::now();
    let correlation = correlation(headers);
    let Some(published) = state.published() else {
        return CallToolResult::error(vec![ContentBlock::text(
            "Internal error. The MCP gate is starting.".to_owned(),
        )]);
    };
    let bytes = match arguments::build(
        &tool.name,
        tool.flattened,
        &tool.request_type,
        tool.params,
        &tool.request,
        arguments,
        published.formats(),
    ) {
        Ok(bytes) => bytes,
        Err(error) => {
            tool.metrics
                .observe(Outcome::UserError, started.elapsed().as_secs_f64());
            tracing::debug!(tool = %tool.name, correlation, error = %error, "MCP arguments are rejected");
            return CallToolResult::error(vec![ContentBlock::text(error.message().to_owned())]);
        }
    };
    let timeout = state.call_timeout;
    let response = tokio::select! {
        _ = cancelled.cancelled() => Err(CallFailure::Cancelled),
        _ = sleep(timeout) => Err(CallFailure::Cancelled),
        result = state.in_process.call_with(
            CallSurface::Mcp,
            extensions,
            &tool.method,
            &bytes,
            headers,
            &correlation,
            timeout,
        ) => match result {
            Ok(response) => Ok(response),
            Err(InProcessError::Status(status)) => Err(CallFailure::Status(status)),
            Err(InProcessError::NotReady) => Err(CallFailure::Internal(
                "the in-process gRPC router is not ready".to_owned(),
            )),
            Err(InProcessError::Transport(message)) => Err(CallFailure::Internal(message)),
        },
    };
    let seconds = started.elapsed().as_secs_f64();
    match response.and_then(|bytes| decode(tool, &bytes, published.formats())) {
        Ok(value) => {
            tool.metrics.observe(Outcome::Ok, seconds);
            tracing::debug!(tool = %tool.name, correlation, elapsed_ms = %(seconds * 1000.0), "MCP tool called");
            CallToolResult::success(vec![ContentBlock::text(value)])
        }
        Err(CallFailure::Status(status)) => {
            let (outcome, text) = failure(&status, &correlation);
            tool.metrics.observe(outcome, seconds);
            tracing::debug!(
                tool = %tool.name,
                correlation,
                code = %status.code(),
                outcome = outcome.name(),
                "MCP tool failed"
            );
            CallToolResult::error(vec![ContentBlock::text(text)])
        }
        Err(CallFailure::Cancelled) => {
            tool.metrics.observe(Outcome::Cancelled, seconds);
            tracing::debug!(tool = %tool.name, correlation, "MCP tool is cancelled");
            CallToolResult::error(vec![ContentBlock::text(
                "The call is cancelled.".to_owned(),
            )])
        }
        Err(CallFailure::Internal(message)) => {
            tool.metrics.observe(Outcome::Error, seconds);
            tracing::warn!(tool = %tool.name, correlation, error = %message, "MCP tool failed internally");
            CallToolResult::error(vec![ContentBlock::text(format!(
                "Internal error. Correlation id: {correlation}"
            ))])
        }
    }
}

/// Разбирает ответ и переводит его в запись для агента.
fn decode(
    tool: &PublishedTool,
    bytes: &[u8],
    formats: &crate::formats::Formats,
) -> Result<String, CallFailure> {
    let message = DynamicMessage::decode(tool.response.clone(), bytes)
        .map_err(|error| CallFailure::Internal(format!("the response is not decoded: {error}")))?;
    let mut value = message
        .serialize_with_options(serde_json::value::Serializer, &serialize_options())
        .map_err(|error| {
            CallFailure::Internal(format!("the response is not serialized: {error}"))
        })?;
    conversion::from_wire(&tool.response, &mut value, formats).map_err(CallFailure::Internal)?;
    serde_json::to_string(&value)
        .map_err(|error| CallFailure::Internal(format!("the response is not written: {error}")))
}

/// Текст ошибки по статусу и исход для метрики.
fn failure(status: &tonic::Status, correlation: &str) -> (Outcome, String) {
    if status.code() == tonic::Code::Cancelled {
        return (Outcome::Cancelled, "The call is cancelled.".to_owned());
    }
    let details = details(status);
    if let Some(message) = details.public_message {
        let text = match details.reason {
            Some(reason) if !reason.is_empty() => format!("{message} [{reason}]"),
            _ => message,
        };
        return (Outcome::UserError, text);
    }
    if status.code() == tonic::Code::InvalidArgument && !status.message().is_empty() {
        return (Outcome::UserError, status.message().to_owned());
    }
    (
        Outcome::Error,
        format!("Internal error. Correlation id: {correlation}"),
    )
}

/// Корреляция из заголовка запроса или новая.
fn correlation(headers: &HeaderMap) -> String {
    headers
        .get(CORRELATION_HEADER)
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
        .map_or_else(|| uuid::Uuid::new_v4().to_string(), str::to_owned)
}

/// Ожидание предела вызова; без предела — вечное ожидание.
async fn sleep(timeout: Option<Duration>) {
    match timeout {
        Some(timeout) => tokio::time::sleep(timeout).await,
        None => std::future::pending().await,
    }
}

/// Причина неудачного вызова.
enum CallFailure {
    /// Метод вернул статус gRPC.
    Status(tonic::Status),
    /// Вызов отменён.
    Cancelled,
    /// Внутренняя ошибка шлюза.
    Internal(String),
}

impl std::fmt::Debug for CallFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Status(status) => write!(formatter, "status({})", status.code()),
            Self::Cancelled => formatter.write_str("cancelled"),
            Self::Internal(message) => write!(formatter, "internal({message})"),
        }
    }
}

#[cfg(test)]
mod tests {
    use http::HeaderMap;

    use super::correlation;

    #[test]
    fn correlation_is_taken_from_the_header_or_generated() {
        let mut headers = HeaderMap::new();
        headers.insert("x-correlation-id", "abc".parse().expect("a value"));
        assert_eq!(correlation(&headers), "abc");
        assert!(!correlation(&HeaderMap::new()).is_empty());
    }
}
