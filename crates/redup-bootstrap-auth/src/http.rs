//! Проверка HTTP-поверхности интеграции: шлюз MCP и нативные REST-эндпоинты модулей.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use tokio_util::sync::CancellationToken;
use tonic::Code;

use crate::metrics::Outcome;
use crate::principal::ExpiredPrincipal;
use crate::reason::Reason;
use crate::state::AuthState;
use crate::surface::{AuthSurface, SurfaceMode};
use crate::token::Failure;

/// Состояние проверки одной HTTP-поверхности.
#[derive(Clone)]
pub(crate) struct HttpAuth {
    pub(crate) state: Arc<AuthState>,
    pub(crate) surface: AuthSurface,
    pub(crate) mode: SurfaceMode,
}

impl HttpAuth {
    /// Обернуть роутер поверхности проверкой.
    pub(crate) fn protect(self, router: Router) -> Router {
        if self.mode == SurfaceMode::Off {
            return router;
        }
        router.layer(axum::middleware::from_fn_with_state(self, middleware))
    }
}

/// Защита HTTP-поверхности, которую интеграция забирает из ядра.
pub(crate) struct HttpSurfaceGuard {
    auth: HttpAuth,
}

impl HttpSurfaceGuard {
    /// Защита поверхности `surface`.
    pub(crate) fn new(state: Arc<AuthState>, surface: AuthSurface) -> Self {
        let mode = state.mode(surface);
        Self {
            auth: HttpAuth {
                state,
                surface,
                mode,
            },
        }
    }
}

impl redup_bootstrap::SurfaceGuard for HttpSurfaceGuard {
    fn enforces(&self) -> bool {
        self.auth.mode == SurfaceMode::Enforce
    }

    fn protect(&self, router: Router) -> Router {
        self.auth.clone().protect(router)
    }
}

/// Проверка HTTP-запроса: без принципала запрос идёт анонимно, при отказе — плоское тело ошибки.
pub(crate) async fn middleware(
    State(auth): State<HttpAuth>,
    mut request: Request,
    next: Next,
) -> Response {
    let token = auth.state.authenticator().extract(request.headers());
    let optional = auth.mode == SurfaceMode::Optional;
    let Some(token) = token else {
        if optional {
            auth.state.metrics().observe(Outcome::Optional);
            return next.run(request).await;
        }
        auth.state.metrics().observe(Outcome::Rejected);
        if auth.mode == SurfaceMode::Shadow {
            tracing::warn!(
                path = request.uri().path(),
                surface = auth.surface.as_str(),
                "Shadow mode: the request would be rejected with AUTH_HEADER_MISSING."
            );
            return next.run(request).await;
        }
        return error_response(Reason::AuthHeaderMissing);
    };

    let cancel = CancellationToken::new();
    let started = std::time::Instant::now();
    let result = auth
        .state
        .authenticator()
        .authenticate(&token, &cancel)
        .await;
    let seconds = started.elapsed().as_secs_f64();
    match result {
        Ok(principal) => {
            auth.state.metrics().validation(seconds);
            auth.state.metrics().observe(Outcome::Ok);
            request.extensions_mut().insert(principal);
            next.run(request).await
        }
        Err(Failure::Unavailable) => {
            auth.state.metrics().validation(seconds);
            auth.state.metrics().observe(Outcome::Unavailable);
            if auth.mode == SurfaceMode::Shadow {
                tracing::warn!(
                    path = request.uri().path(),
                    surface = auth.surface.as_str(),
                    "Shadow mode: the request would be rejected with AUTH_KEYS_UNAVAILABLE."
                );
                return next.run(request).await;
            }
            error_response(Reason::AuthKeysUnavailable)
        }
        Err(Failure::Cancelled) => error_response(Reason::AuthHeaderMissing),
        Err(Failure::Rejected(reason)) if optional && auth.mode != SurfaceMode::Shadow => {
            auth.state.metrics().validation(seconds);
            let expired = if reason == Reason::JwtExpired {
                match auth
                    .state
                    .authenticator()
                    .authenticate_expired(&token, &cancel)
                    .await
                {
                    Ok(principal) => principal,
                    Err(Failure::Unavailable) => {
                        auth.state.metrics().observe(Outcome::Unavailable);
                        return error_response(Reason::AuthKeysUnavailable);
                    }
                    Err(Failure::Cancelled) => return error_response(reason),
                    Err(Failure::Rejected(_)) => None,
                }
            } else {
                None
            };
            auth.state.metrics().observe(if expired.is_some() {
                Outcome::Expired
            } else {
                Outcome::Ignored
            });
            if let Some(expired) = expired {
                request.extensions_mut().insert(ExpiredPrincipal(expired));
            }
            drop_auth_headers(&mut request, auth.state.config().header_names());
            tracing::debug!(
                path = request.uri().path(),
                surface = auth.surface.as_str(),
                reason = reason.as_str(),
                "optional authentication: the token is ignored"
            );
            next.run(request).await
        }
        Err(Failure::Rejected(reason)) => {
            auth.state.metrics().validation(seconds);
            auth.state.metrics().observe(Outcome::Rejected);
            if auth.mode == SurfaceMode::Shadow {
                tracing::warn!(
                    path = request.uri().path(),
                    surface = auth.surface.as_str(),
                    reason = reason.as_str(),
                    "Shadow mode: the request would be rejected."
                );
                return next.run(request).await;
            }
            error_response(reason)
        }
    }
}

/// Плоское тело ошибки аутентификации: `{"code","status","message","reason"}`.
fn error_response(reason: Reason) -> Response {
    let code = reason.code();
    let status = match code {
        Code::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        _ => StatusCode::UNAUTHORIZED,
    };
    let status_name = match code {
        Code::Unavailable => "UNAVAILABLE",
        _ => "UNAUTHENTICATED",
    };
    let body = serde_json::json!({
        "code": code as i32,
        "status": status_name,
        "message": reason.message(),
        "reason": reason.as_str(),
    });
    (
        status,
        [(CONTENT_TYPE, "application/json; charset=utf-8")],
        body.to_string(),
    )
        .into_response()
}

/// Убрать заголовки с токеном: проблемный токен не должен уехать в вызов инструмента.
fn drop_auth_headers(request: &mut Request, names: &[String]) {
    for name in names {
        request.headers_mut().remove(name.as_str());
    }
}
