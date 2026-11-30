//! Внутренний вызов gRPC-метода через роутер платформы: без сети и с той же границей запроса.

use std::fmt;

use axum::Router;
use bytes::Bytes;
use http::HeaderMap;
use http::header::{CONTENT_LENGTH, CONTENT_TYPE, HOST, TE};
use http_body_util::BodyExt as _;
use prost::Message as _;
use prost_reflect::{DescriptorPool, DynamicMessage};
use redup_bootstrap_grpc::{CallSurface, HttpRoute, InternalCall};
use tonic::Status;
use tower::ServiceExt as _;

/// Ошибка внутреннего вызова.
pub(crate) enum CallError {
    /// Метод вернул статус gRPC.
    Status(Status),
    /// Кадр ответа не разобран.
    Transport(String),
}

impl fmt::Display for CallError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Status(status) => write!(formatter, "the call failed: {status}"),
            Self::Transport(message) => formatter.write_str(message),
        }
    }
}

/// Вызывает метод `route` с сообщением `message` и разбирает ответ типа `route.response`.
pub(crate) async fn invoke(
    grpc: &Router,
    pool: &DescriptorPool,
    route: HttpRoute,
    message: &DynamicMessage,
    headers: &HeaderMap,
    correlation: &str,
    timeout: std::time::Duration,
) -> Result<DynamicMessage, CallError> {
    let request = request(route, message, headers, correlation, timeout)?;
    let response = match grpc.clone().oneshot(request).await {
        Ok(response) => response,
        Err(never) => match never {},
    };
    if let Some(status) = Status::from_header_map(response.headers())
        && status.code() != tonic::Code::Ok
    {
        return Err(CallError::Status(status));
    }
    let collected =
        response.into_body().collect().await.map_err(|error| {
            CallError::Transport(format!("the response body is not read: {error}"))
        })?;
    let trailer_status = collected.trailers().and_then(Status::from_header_map);
    if let Some(status) = trailer_status
        && status.code() != tonic::Code::Ok
    {
        return Err(CallError::Status(status));
    }
    let bytes = collected.to_bytes();
    let payload = frame(&bytes)?;
    let descriptor = pool.get_message_by_name(route.response()).ok_or_else(|| {
        CallError::Transport(format!(
            "the response type '{}' is not found in the descriptor set",
            route.response()
        ))
    })?;
    DynamicMessage::decode(descriptor, payload)
        .map_err(|error| CallError::Transport(format!("the response is not decoded: {error}")))
}

/// Собирает HTTP/2-запрос gRPC с тем же контекстом, что пришёл на REST-границу.
fn request(
    route: HttpRoute,
    message: &DynamicMessage,
    headers: &HeaderMap,
    correlation: &str,
    timeout: std::time::Duration,
) -> Result<http::Request<tonic::body::Body>, CallError> {
    let message = message.encode_to_vec();
    let mut frame = Vec::with_capacity(message.len() + 5);
    frame.push(0);
    frame.extend_from_slice(&(message.len() as u32).to_be_bytes());
    frame.extend_from_slice(&message);

    let mut builder = http::Request::builder()
        .method(http::Method::POST)
        .uri(route.grpc_path());
    let Some(target) = builder.headers_mut() else {
        return Err(CallError::Transport(
            "the internal request has no headers".to_owned(),
        ));
    };
    for (name, value) in headers {
        if name == HOST
            || name == CONTENT_LENGTH
            || name == CONTENT_TYPE
            || name == TE
            || name == http::header::CONNECTION
            || name == http::header::TRANSFER_ENCODING
            || name == http::header::ACCEPT
            || name == http::header::ACCEPT_ENCODING
            || name.as_str().starts_with("grpc-")
        {
            continue;
        }
        target.insert(name, value.clone());
    }
    target.insert(
        CONTENT_TYPE,
        http::HeaderValue::from_static("application/grpc"),
    );
    target.insert(TE, http::HeaderValue::from_static("trailers"));
    target.insert(
        "grpc-accept-encoding",
        http::HeaderValue::from_static("identity"),
    );
    target.insert(
        redup_bootstrap_grpc::CORRELATION_HEADER,
        http::HeaderValue::from_str(correlation)
            .unwrap_or_else(|_| http::HeaderValue::from_static("")),
    );
    target.insert(
        redup_bootstrap_grpc::TIMEOUT_HEADER,
        http::HeaderValue::from_str(&timeout_header(timeout))
            .unwrap_or_else(|_| http::HeaderValue::from_static("15S")),
    );
    let body = tonic::body::Body::new(http_body_util::Full::new(Bytes::from(frame)));
    let mut request = builder.body(body).map_err(|error| {
        CallError::Transport(format!("the internal request is not built: {error}"))
    })?;
    request.extensions_mut().insert(CallSurface::Transcoding);
    request.extensions_mut().insert(InternalCall);
    Ok(request)
}

/// Заголовок `grpc-timeout`: целые секунды — `S`, иначе миллисекунды — `m`.
fn timeout_header(timeout: std::time::Duration) -> String {
    let millis = timeout.as_millis().max(1);
    if millis.is_multiple_of(1000) {
        format!("{}S", millis / 1000)
    } else {
        format!("{millis}m")
    }
}

/// Достаёт тело первого кадра gRPC.
fn frame(bytes: &[u8]) -> Result<&[u8], CallError> {
    if bytes.is_empty() {
        return Ok(&[]);
    }
    if bytes.len() < 5 {
        return Err(CallError::Transport(
            "the gRPC frame is shorter than its header".to_owned(),
        ));
    }
    if bytes[0] != 0 {
        return Err(CallError::Transport(
            "a compressed gRPC response is not supported".to_owned(),
        ));
    }
    let length = u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]) as usize;
    let end = 5usize
        .checked_add(length)
        .filter(|end| *end <= bytes.len())
        .ok_or_else(|| CallError::Transport("the gRPC frame is truncated".to_owned()))?;
    Ok(&bytes[5..end])
}
