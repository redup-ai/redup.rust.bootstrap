//! REST-поверхность транскодинга: сборка, разбор запроса и ответ.

use std::collections::BTreeMap;

use axum::Router;
use axum::body::Bytes;
use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use prost::Message as _;
use prost_reflect::DescriptorPool;
use prost_types::FileDescriptorSet;
use redup_bootstrap_grpc::{CORRELATION_HEADER, Exposure, HttpRoute};
use tonic::Status;
use uuid::Uuid;

use crate::call::{self, CallError};
use crate::config::TranscodingConfig;
use crate::error::{self, BuildError};
use crate::json;
use crate::request;
use crate::route::Conflict;
use crate::route::{Match, RouteTable};

/// Предел тела REST-запроса транскодинга; тела больше передаются через gRPC.
///
/// Запас к декларированной загрузке документов с блобами до 100 МБ: JSON-проекция блоба
/// кодирует его base64 и занимает примерно на треть больше.
const MAX_BODY: usize = 200 * 1024 * 1024;

/// Транскодинг gRPC в REST: таблица маршрутов, дескрипторы и внутренний gRPC-роутер.
pub struct Transcoder {
    routes: RouteTable,
    pool: DescriptorPool,
    grpc: Router,
    exposure: Exposure,
    remove_enum_prefix: bool,
    timeout: std::time::Duration,
}

impl Transcoder {
    /// Собирает поверхность по маршрутам кодогенерации и дескрипторам привязанных служб.
    ///
    /// # Ошибки
    ///
    /// Некорректный шаблон, повтор маршрута, нечитаемый набор дескрипторов или отсутствие типа
    /// запроса либо ответа в наборе.
    pub fn build(
        routes: Vec<HttpRoute>,
        descriptors: Vec<Vec<u8>>,
        config: TranscodingConfig,
        grpc: Router,
        timeout: std::time::Duration,
    ) -> Result<Self, BuildError> {
        let pool = descriptor_pool(&descriptors)?;
        for route in &routes {
            for name in [route.request(), route.response()] {
                if pool.get_message_by_name(name).is_none() {
                    return Err(BuildError::new(format!(
                        "the message type '{name}' of '{}' is not found in the descriptor set",
                        route.grpc_path()
                    )));
                }
            }
        }
        Ok(Self {
            routes: RouteTable::build(routes)?,
            pool,
            grpc,
            exposure: config.error_exposure(),
            remove_enum_prefix: config.remove_enum_prefix(),
            timeout,
        })
    }

    /// Обрабатывает REST-запрос.
    pub async fn handle(&self, request: Request) -> Response {
        let method = request.method().as_str().to_owned();
        let path = request.uri().path().to_owned();
        let query = request.uri().query().map(str::to_owned);
        let headers = request.headers().clone();
        let correlation = correlation(&headers);
        match self.routes.find(&method, &path) {
            Match::Found { route, params } => {
                self.transcode(route, params, query, headers, request, &correlation)
                    .await
            }
            Match::MethodNotAllowed => error::flat(
                StatusCode::METHOD_NOT_ALLOWED,
                tonic::Code::Unimplemented,
                "The HTTP method is not allowed for this path.",
                None,
            ),
            Match::NotFound => (StatusCode::NOT_FOUND, "Not found").into_response(),
        }
    }

    /// Перекрытия маршрутов с нативными путями REST.
    pub fn conflicts(&self, native: &[&str]) -> Vec<Conflict> {
        self.routes.conflicts(native)
    }

    /// Обрабатывает найденный маршрут.
    async fn transcode(
        &self,
        route: HttpRoute,
        params: Vec<(String, String)>,
        query: Option<String>,
        headers: HeaderMap,
        request: Request,
        correlation: &str,
    ) -> Response {
        let body = match axum::body::to_bytes(request.into_body(), MAX_BODY).await {
            Ok(body) => body,
            Err(error) => {
                tracing::debug!(%error, "the REST request body is too large");
                return error::flat(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    tonic::Code::ResourceExhausted,
                    "The request body is too large.",
                    None,
                );
            }
        };
        if route.body() == "*" && !body.is_empty() && !accepts_json(&headers) {
            return error::client_error(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                tonic::Code::InvalidArgument,
                "The request body must be application/json.",
                correlation,
            );
        }
        let body = if route.body() == "*" && body.is_empty() {
            Bytes::new()
        } else {
            body
        };
        let message =
            match request::build(&self.pool, route, &params, query.as_deref(), body.as_ref()) {
                Ok(message) => message,
                Err(error) => {
                    return error::client_error(
                        StatusCode::BAD_REQUEST,
                        tonic::Code::InvalidArgument,
                        &error.to_string(),
                        correlation,
                    );
                }
            };
        let response = match call::invoke(
            &self.grpc,
            &self.pool,
            route,
            &message,
            &headers,
            correlation,
            self.timeout,
        )
        .await
        {
            Ok(response) => response,
            Err(CallError::Status(status)) => {
                return error::response(&status, self.exposure, correlation);
            }
            Err(CallError::Transport(message)) => {
                tracing::error!(%message, "the transcoded call failed");
                let status = Status::internal(message);
                return error::response(&status, self.exposure, correlation);
            }
        };
        let value = match json::serialize(&response, self.remove_enum_prefix) {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(%error, "the transcoded response is not serialized");
                let status = Status::internal(error.to_string());
                return error::response(&status, self.exposure, correlation);
            }
        };
        match serde_json::to_vec(&value) {
            Ok(bytes) => (
                StatusCode::OK,
                [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
                bytes,
            )
                .into_response(),
            Err(error) => {
                tracing::error!(%error, "the transcoded response is not encoded");
                let status = Status::internal(error.to_string());
                error::response(&status, self.exposure, correlation)
            }
        }
    }
}

/// Идентификатор корреляции из заголовков; если его нет — новый.
fn correlation(headers: &HeaderMap) -> String {
    headers
        .get(CORRELATION_HEADER)
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
        .map_or_else(|| Uuid::new_v4().to_string(), str::to_owned)
}

/// Принимает ли запрос тело JSON.
fn accepts_json(headers: &HeaderMap) -> bool {
    let Some(value) = headers.get(header::CONTENT_TYPE) else {
        return true;
    };
    let Ok(value) = value.to_str() else {
        return false;
    };
    let value = value.split(';').next().unwrap_or(value).trim();
    value.eq_ignore_ascii_case("application/json")
        || (value.starts_with("application/") && value.ends_with("+json"))
}

/// Собирает один набор дескрипторов из наборов привязанных служб.
fn descriptor_pool(descriptors: &[Vec<u8>]) -> Result<DescriptorPool, BuildError> {
    let mut files: BTreeMap<String, prost_types::FileDescriptorProto> = BTreeMap::new();
    for bytes in descriptors {
        let set = FileDescriptorSet::decode(bytes.as_slice()).map_err(|error| {
            BuildError::new(format!("the descriptor set is not decoded: {error}"))
        })?;
        for file in set.file {
            files.entry(file.name().to_owned()).or_insert(file);
        }
    }
    let set = FileDescriptorSet {
        file: files.into_values().collect(),
    };
    let bytes = set.encode_to_vec();
    DescriptorPool::decode(bytes.as_slice())
        .map_err(|error| BuildError::new(format!("the descriptor pool is not built: {error}")))
}
