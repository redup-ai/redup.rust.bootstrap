//! Роутер слушателя: пробы, метрики и страницы сведений под общим учётом запросов.

use std::time::Instant;

use axum::Router;
use axum::extract::{MatchedPath, Path, Request, State};
use axum::http::{Method, Version, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use tracing::Instrument;

use crate::listener::Routes;
use crate::telemetry::pages::{self, Page};
use crate::telemetry::request;

/// Тип содержимого текстовых ответов.
const TEXT: &str = "text/plain; charset=utf-8";

/// Тип содержимого текста Prometheus.
const METRICS: &str = "text/plain; version=0.0.4; charset=utf-8";

/// Тип содержимого страниц.
const HTML: &str = "text/html; charset=utf-8";

/// Методы, у которых есть своя метка; прочие обозначаются `_OTHER`, чтобы метка не разрасталась.
const METHODS: [Method; 9] = [
    Method::GET,
    Method::HEAD,
    Method::POST,
    Method::PUT,
    Method::DELETE,
    Method::CONNECT,
    Method::OPTIONS,
    Method::TRACE,
    Method::PATCH,
];

/// Метка метода, который не входит в стандартные.
const OTHER_METHOD: &str = "_OTHER";

/// Маршрут запроса, не подошедшего ни под один путь.
const UNMATCHED: &str = "unmatched";

/// Роутер слушателя. Каждый запрос охватывается отрезком трассировки и попадает в метрики.
pub(crate) fn router(routes: Routes) -> Router {
    crate::probes::router()
        .route("/metrics", get(metrics))
        .route("/info", get(index))
        .route("/info/{name}", get(module))
        .route("/config", get(configs))
        .route("/config/{name}", get(config))
        .layer(axum::middleware::from_fn_with_state(
            routes.clone(),
            instrument,
        ))
        .with_state(routes)
}

/// Текст Prometheus: метрики инстанса со всеми прикладными.
async fn metrics(State(routes): State<Routes>) -> Response {
    let text = routes.telemetry.render(&routes.info.dependency_metrics());
    ([(header::CONTENT_TYPE, METRICS)], text).into_response()
}

async fn index(State(routes): State<Routes>) -> Response {
    page(Page::Index, &routes)
}

async fn module(State(routes): State<Routes>, Path(name): Path<String>) -> Response {
    page(Page::Module(&name), &routes)
}

async fn configs(State(routes): State<Routes>) -> Response {
    page(Page::Configs, &routes)
}

async fn config(State(routes): State<Routes>, Path(name): Path<String>) -> Response {
    page(Page::Config(&name), &routes)
}

/// Страница сведений; неизвестное имя — `404 Not found`.
fn page(page: Page<'_>, routes: &Routes) -> Response {
    let html = pages::render(page, &routes.info.info());
    let (status, content, body) = match html {
        Some(html) => (axum::http::StatusCode::OK, HTML, html),
        None => (
            axum::http::StatusCode::NOT_FOUND,
            TEXT,
            "Not found".to_owned(),
        ),
    };
    (status, [(header::CONTENT_TYPE, content)], body).into_response()
}

/// Учёт запроса: отрезок трассировки с идентификаторами из заголовков, длительность в метриках.
async fn instrument(State(routes): State<Routes>, request: Request, next: Next) -> Response {
    let started = Instant::now();
    let method = request.method().clone();
    let version = request.version();
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or_else(|| UNMATCHED.to_owned(), |path| path.as_str().to_owned());
    let opened = request::open(request.headers(), &route, method.as_str());
    let span = opened.span;
    let outcome = next.run(request).instrument(span.clone()).await;
    let status = outcome.status().as_u16();
    // Код ответа — целое число: так его записывают в атрибуты отрезка трассировки.
    span.record("http.status_code", i64::from(status));
    let elapsed = started.elapsed();
    routes.telemetry.rest_call(elapsed);
    routes.telemetry.http_request(
        method_label(&method),
        status,
        &route,
        protocol(version),
        elapsed,
    );
    let elapsed_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
    span.in_scope(|| {
        tracing::debug!(status, elapsed_ms, "request handled");
    });
    outcome
}

/// Метка метода: стандартный метод пишется как есть, прочие — `_OTHER`.
fn method_label(method: &Method) -> &str {
    if METHODS.contains(method) {
        method.as_str()
    } else {
        OTHER_METHOD
    }
}

/// Версия протокола запроса в обозначении HTTP-семантики.
fn protocol(version: Version) -> &'static str {
    match version {
        Version::HTTP_10 => "1.0",
        Version::HTTP_11 => "1.1",
        Version::HTTP_2 => "2",
        Version::HTTP_3 => "3",
        _ => "",
    }
}
