//! Вызов gRPC-метода в процессе: тот же роутер, что у слушателя, но без сети.
//!
//! Транскодинг REST и шлюз MCP пользуются этим путём, поэтому предел, метрики, корреляция,
//! крайние сроки и контракт ошибки действуют так же, как на сетевом вызове. Роутер ставит ядро
//! после сборки служб; до этого момента вызов отвечает [`InProcessError::NotReady`].

use std::fmt;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bytes::Bytes;
use http::header::{CONTENT_TYPE, TE};
use http::{Extensions, HeaderMap};
use http_body_util::BodyExt as _;
use tonic::Status;
use tower::ServiceExt as _;

use crate::internal::InternalCall;
use crate::surface::CallSurface;

/// Роутер gRPC, доступный модулям для вызова методов в процессе.
#[derive(Clone, Default)]
pub struct InProcess {
    router: Arc<OnceLock<axum::Router>>,
}

/// Роутер уже был установлен.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlreadySet;

impl fmt::Display for AlreadySet {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("the in-process gRPC router is set twice")
    }
}

impl std::error::Error for AlreadySet {}

/// Ошибка вызова в процессе.
#[derive(Debug)]
pub enum InProcessError {
    /// Роутер ещё не собран: инстанс не дошёл до запуска слушателей.
    NotReady,
    /// Метод вернул статус gRPC.
    Status(Status),
    /// Кадр ответа не разобран или ответ не получен.
    Transport(String),
}

impl fmt::Display for InProcessError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotReady => formatter.write_str("the in-process gRPC router is not ready"),
            Self::Status(status) => write!(formatter, "the in-process call failed: {status}"),
            Self::Transport(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for InProcessError {}

impl InProcess {
    /// Пустой вызов: роутер появится после сборки инстанса.
    pub fn new() -> Self {
        Self::default()
    }

    /// Поставить роутер. Повторная установка — ошибка.
    ///
    /// # Ошибки
    ///
    /// [`AlreadySet`] — роутер уже поставлен.
    pub fn set(&self, router: axum::Router) -> Result<(), AlreadySet> {
        self.router.set(router).map_err(|_| AlreadySet)
    }

    /// Роутер готов принимать вызовы.
    pub fn is_ready(&self) -> bool {
        self.router.get().is_some()
    }

    /// Вызвать метод `path` с сообщением `message` и вернуть тело ответа без кадра gRPC.
    ///
    /// `headers` — заголовки исходного запроса: прикладные переносятся, служебные HTTP и gRPC
    /// отбрасываются. `correlation` попадает в [`crate::CORRELATION_HEADER`]; `timeout` задаёт
    /// `grpc-timeout`, если он есть.
    ///
    /// # Ошибки
    ///
    /// [`InProcessError`] — роутер не готов, метод вернул статус или ответ не разобран.
    pub async fn call(
        &self,
        path: &str,
        message: &[u8],
        headers: &HeaderMap,
        correlation: &str,
        timeout: Option<Duration>,
    ) -> Result<Vec<u8>, InProcessError> {
        self.call_on(
            CallSurface::Grpc,
            path,
            message,
            headers,
            correlation,
            timeout,
        )
        .await
    }

    /// То же с явной поверхностью вызова: транскодер объявляет `transcoding`, шлюз MCP — `mcp`.
    ///
    /// # Ошибки
    ///
    /// [`InProcessError`] — роутер не готов, метод вернул статус или ответ не разобран.
    pub async fn call_on(
        &self,
        surface: CallSurface,
        path: &str,
        message: &[u8],
        headers: &HeaderMap,
        correlation: &str,
        timeout: Option<Duration>,
    ) -> Result<Vec<u8>, InProcessError> {
        self.call_with(
            surface,
            &Extensions::new(),
            path,
            message,
            headers,
            correlation,
            timeout,
        )
        .await
    }

    /// То же с расширениями запроса: они копируются в вызов, и обработчик получает их так же,
    /// как получил бы на своей поверхности (например, принципала, проверенного шлюзом).
    ///
    /// # Ошибки
    ///
    /// [`InProcessError`] — роутер не готов, метод вернул статус или ответ не разобран.
    #[allow(clippy::too_many_arguments)]
    pub async fn call_with(
        &self,
        surface: CallSurface,
        extensions: &Extensions,
        path: &str,
        message: &[u8],
        headers: &HeaderMap,
        correlation: &str,
        timeout: Option<Duration>,
    ) -> Result<Vec<u8>, InProcessError> {
        let Some(router) = self.router.get() else {
            return Err(InProcessError::NotReady);
        };
        let request = request(
            surface,
            extensions,
            path,
            message,
            headers,
            correlation,
            timeout,
        )?;
        let response = match router.clone().oneshot(request).await {
            Ok(response) => response,
            Err(never) => match never {},
        };
        if let Some(status) = Status::from_header_map(response.headers())
            && status.code() != tonic::Code::Ok
        {
            return Err(InProcessError::Status(status));
        }
        let collected = response.into_body().collect().await.map_err(|error| {
            InProcessError::Transport(format!("the response body is not read: {error}"))
        })?;
        if let Some(status) = collected.trailers().and_then(Status::from_header_map)
            && status.code() != tonic::Code::Ok
        {
            return Err(InProcessError::Status(status));
        }
        frame(&collected.to_bytes())
    }
}

/// Собирает HTTP/2-запрос gRPC с контекстом исходного запроса.
fn request(
    surface: CallSurface,
    extensions: &Extensions,
    path: &str,
    message: &[u8],
    headers: &HeaderMap,
    correlation: &str,
    timeout: Option<Duration>,
) -> Result<http::Request<tonic::body::Body>, InProcessError> {
    let mut frame = Vec::with_capacity(message.len() + 5);
    frame.push(0);
    frame.extend_from_slice(&(message.len() as u32).to_be_bytes());
    frame.extend_from_slice(message);

    let mut builder = http::Request::builder()
        .method(http::Method::POST)
        .uri(path);
    let Some(target) = builder.headers_mut() else {
        return Err(InProcessError::Transport(
            "the in-process request has no headers".to_owned(),
        ));
    };
    for (name, value) in headers {
        if is_service_header(name.as_str()) {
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
        crate::CORRELATION_HEADER,
        http::HeaderValue::from_str(correlation)
            .unwrap_or_else(|_| http::HeaderValue::from_static("")),
    );
    if let Some(timeout) = timeout {
        target.insert(
            crate::TIMEOUT_HEADER,
            http::HeaderValue::from_str(&timeout_header(timeout))
                .unwrap_or_else(|_| http::HeaderValue::from_static("15S")),
        );
    }
    let body = tonic::body::Body::new(http_body_util::Full::new(Bytes::from(frame)));
    let mut request = builder.body(body).map_err(|error| {
        InProcessError::Transport(format!("the in-process request is not built: {error}"))
    })?;
    request.extensions_mut().extend(extensions.clone());
    request.extensions_mut().insert(surface);
    request.extensions_mut().insert(InternalCall);
    Ok(request)
}

/// Служебный заголовок HTTP или gRPC: он принадлежит транспорту, а не вызову.
fn is_service_header(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(
        name.as_str(),
        "host"
            | "content-length"
            | "content-type"
            | "te"
            | "connection"
            | "transfer-encoding"
            | "accept"
            | "accept-encoding"
            | "mcp-session-id"
            | "mcp-protocol-version"
            | "last-event-id"
            | "x-correlation-id"
    ) || name.starts_with("grpc-")
        || name.starts_with("sec-")
}

/// Заголовок `grpc-timeout`: целые секунды — `S`, иначе миллисекунды — `m`.
fn timeout_header(timeout: Duration) -> String {
    let millis = timeout.as_millis().max(1);
    if millis.is_multiple_of(1000) {
        format!("{}S", millis / 1000)
    } else {
        format!("{millis}m")
    }
}

/// Достаёт тело первого кадра gRPC.
fn frame(bytes: &[u8]) -> Result<Vec<u8>, InProcessError> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    if bytes.len() < 5 {
        return Err(InProcessError::Transport(
            "the gRPC frame is shorter than its header".to_owned(),
        ));
    }
    if bytes[0] != 0 {
        return Err(InProcessError::Transport(
            "a compressed gRPC response is not supported".to_owned(),
        ));
    }
    let length = u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]) as usize;
    let end = 5usize
        .checked_add(length)
        .filter(|end| *end <= bytes.len())
        .ok_or_else(|| InProcessError::Transport("the gRPC frame is truncated".to_owned()))?;
    Ok(bytes[5..end].to_vec())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use axum::Router;
    use axum::body::Body;
    use axum::routing::any;
    use http::HeaderMap;

    use super::{InProcess, InProcessError, frame, is_service_header, timeout_header};

    #[test]
    fn service_headers_are_recognized() {
        assert!(is_service_header("Host"));
        assert!(is_service_header("grpc-timeout"));
        assert!(is_service_header("Mcp-Session-Id"));
        assert!(!is_service_header("authorization"));
        assert!(!is_service_header("x-application"));
    }

    #[test]
    fn timeout_is_written_in_seconds_or_milliseconds() {
        assert_eq!(timeout_header(Duration::from_secs(15)), "15S");
        assert_eq!(timeout_header(Duration::from_millis(1500)), "1500m");
    }

    #[test]
    fn frame_is_extracted() {
        let payload = frame(b"\x00\x00\x00\x00\x03abc").expect("a frame");
        assert_eq!(payload, b"abc");
    }

    #[test]
    fn truncated_frame_is_an_error() {
        assert!(matches!(
            frame(b"\x00\x00\x00\x00\x05ab"),
            Err(InProcessError::Transport(_))
        ));
    }

    #[tokio::test]
    async fn call_is_rejected_until_the_router_is_set() {
        let call = InProcess::new();
        let error = call
            .call("/test/Method", b"", &HeaderMap::new(), "id", None)
            .await
            .expect_err("not ready");
        assert!(matches!(error, InProcessError::NotReady));
    }

    #[tokio::test]
    async fn call_reads_a_framed_response() {
        let router = Router::new().route(
            "/test.Service/Method",
            any(|| async {
                let mut frame = vec![0u8];
                frame.extend_from_slice(&2u32.to_be_bytes());
                frame.extend_from_slice(b"ok");
                ([("content-type", "application/grpc")], Body::from(frame))
            }),
        );
        let call = InProcess::new();
        call.set(router).expect("the router is set");
        let response = call
            .call("/test.Service/Method", b"", &HeaderMap::new(), "id", None)
            .await
            .expect("a response");
        assert_eq!(response, b"ok");
    }

    #[tokio::test]
    async fn call_passes_application_headers() {
        let router = Router::new().route(
            "/test.Service/Method",
            any(|request: http::Request<Body>| async move {
                let value = request
                    .headers()
                    .get("authorization")
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or_default()
                    .to_owned();
                let mut frame = vec![0u8];
                frame.extend_from_slice(&(value.len() as u32).to_be_bytes());
                frame.extend_from_slice(value.as_bytes());
                ([("content-type", "application/grpc")], Body::from(frame))
            }),
        );
        let call = InProcess::new();
        call.set(router).expect("the router is set");
        let mut headers = HeaderMap::new();
        headers.insert("authorization", "Bearer token".parse().expect("a value"));
        let response = call
            .call("/test.Service/Method", b"", &headers, "id", None)
            .await
            .expect("a response");
        assert_eq!(response, b"Bearer token");
    }
}
