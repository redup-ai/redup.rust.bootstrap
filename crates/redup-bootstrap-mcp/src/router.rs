//! HTTP-поверхность шлюза MCP: `/mcp` и `/mcp/{группа}` без состояния.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use tokio_util::sync::CancellationToken;
use tower::ServiceExt as _;

use crate::config::McpConfig;
use crate::gateway::GatewayState;
use crate::server::{Server, VisibleGroup};

/// Состояние HTTP-поверхности.
#[derive(Clone)]
struct Surface {
    transport: StreamableHttpService<Server, NeverSessionManager>,
    state: Arc<GatewayState>,
}

/// Роутер шлюза: агрегат и группы инструментов.
///
/// Запрос за пределами объявленных групп получает `404`: пустой список инструментов на
/// неизвестном пути скрывал бы опечатку.
pub(crate) fn build(
    state: Arc<GatewayState>,
    config: &McpConfig,
    token: CancellationToken,
) -> Router {
    let mut transport = StreamableHttpServerConfig::default();
    // Реплики без привязки сессии: состояние клиента не хранится.
    transport.legacy_session_mode = false;
    transport.json_response = true;
    transport.cancellation_token = token;
    if let Some(hosts) = config.allowed_hosts() {
        transport.allowed_hosts = hosts.to_vec();
    } else {
        // Служба стоит за ingress: проверка Host — забота прокси, а не шлюза.
        transport.allowed_hosts.clear();
    }
    let factory = {
        let state = Arc::clone(&state);
        move || Ok(Server::new(Arc::clone(&state)))
    };
    let transport =
        StreamableHttpService::new(factory, Arc::new(NeverSessionManager::default()), transport);
    Router::new()
        .route("/mcp", any(aggregate))
        .route("/mcp/{*rest}", any(group))
        .with_state(Surface { transport, state })
}

/// Агрегат всех групп.
async fn aggregate(State(surface): State<Surface>, request: Request) -> Response {
    serve(surface, None, request).await
}

/// Группа инструментов; неизвестная — `404`.
async fn group(
    State(surface): State<Surface>,
    Path(rest): Path<String>,
    request: Request,
) -> Response {
    if rest.is_empty() || rest.contains('/') {
        return not_found();
    }
    let Some(published) = surface.state.published() else {
        return starting();
    };
    if !published.has_group(&rest) {
        return not_found();
    }
    serve(surface, Some(rest), request).await
}

/// Передаёт запрос транспорту MCP с видимой группой.
async fn serve(surface: Surface, group: Option<String>, mut request: Request) -> Response {
    request.extensions_mut().insert(VisibleGroup(group));
    let response = match surface.transport.oneshot(request).await {
        Ok(response) => response,
        Err(never) => match never {},
    };
    let (parts, body) = response.into_parts();
    Response::from_parts(parts, axum::body::Body::new(body))
}

/// Путь под `/mcp`, которого нет.
fn not_found() -> Response {
    (StatusCode::NOT_FOUND, "Not found").into_response()
}

/// Шлюз ещё собирает каталог.
fn starting() -> Response {
    (StatusCode::SERVICE_UNAVAILABLE, "MCP is starting").into_response()
}
