//! Точка принуждения на gRPC-границе: проверка вызова до метода службы.

use std::sync::Arc;
use std::time::Instant;

use axum::body::Body;
use http::Request;
use redup_bootstrap::CallGuard;
use redup_bootstrap_grpc::CallSurface;
use tokio_util::sync::CancellationToken;
use tonic::Status;

use crate::metrics::Outcome;
use crate::principal::ExpiredPrincipal;
use crate::reason::Reason;
use crate::state::AuthState;
use crate::surface::{AuthSurface, SurfaceMode};
use crate::token::Failure;

/// Проверка входящего gRPC-вызова.
pub(crate) struct GrpcGuard {
    state: Arc<AuthState>,
}

impl GrpcGuard {
    /// Проверка поверх состояния аутентификации.
    pub(crate) fn new(state: Arc<AuthState>) -> Self {
        Self { state }
    }
}

#[async_trait::async_trait]
impl CallGuard for GrpcGuard {
    async fn guard(&self, request: &mut Request<Body>) -> Result<(), Status> {
        let surface = request
            .extensions()
            .get::<CallSurface>()
            .copied()
            .unwrap_or_default();
        let surface = match surface {
            CallSurface::Grpc => AuthSurface::Grpc,
            CallSurface::Transcoding => AuthSurface::Transcoding,
            // Шлюз MCP проверяет запрос целиком на своей HTTP-границе; принципал приходит
            // в вызов расширениями, и повторная проверка здесь не нужна.
            CallSurface::Mcp => return Ok(()),
        };
        let mode = self.state.mode(surface);
        if mode == SurfaceMode::Off {
            return Ok(());
        }
        let method = request.uri().path().to_owned();
        let decision = self.state.classify(&method);
        let token = self.state.authenticator().extract(request.headers());
        let cancel = request
            .extensions()
            .get::<CancellationToken>()
            .cloned()
            .unwrap_or_default();

        if decision.step_up {
            return self.step_up(request, mode, &method, token, &cancel).await;
        }
        if decision.anonymous {
            self.state.metrics().observe(Outcome::Anonymous);
            return Ok(());
        }
        let optional = decision.optional || mode == SurfaceMode::Optional;
        let Some(token) = token else {
            if optional {
                self.state.metrics().observe(Outcome::Optional);
                return Ok(());
            }
            self.state.metrics().observe(Outcome::Rejected);
            return match mode {
                SurfaceMode::Shadow => {
                    tracing::warn!(
                        method,
                        "Shadow mode: the call would be rejected with AUTH_HEADER_MISSING."
                    );
                    Ok(())
                }
                _ => Err(Reason::AuthHeaderMissing.status()),
            };
        };

        let started = Instant::now();
        let result = self
            .state
            .authenticator()
            .authenticate(&token, &cancel)
            .await;
        let seconds = started.elapsed().as_secs_f64();
        match result {
            Ok(principal) => {
                self.state.metrics().validation(seconds);
                self.state.metrics().observe(Outcome::Ok);
                request.extensions_mut().insert(principal);
                Ok(())
            }
            Err(Failure::Unavailable) => {
                self.state.metrics().validation(seconds);
                self.state.metrics().observe(Outcome::Unavailable);
                if mode == SurfaceMode::Shadow {
                    tracing::warn!(
                        method,
                        "Shadow mode: the call would be rejected with AUTH_KEYS_UNAVAILABLE."
                    );
                    return Ok(());
                }
                Err(Reason::AuthKeysUnavailable.status())
            }
            Err(Failure::Cancelled) => Err(Status::cancelled("The call is cancelled.")),
            Err(Failure::Rejected(reason)) if optional && mode != SurfaceMode::Shadow => {
                self.state.metrics().validation(seconds);
                let expired = if reason == Reason::JwtExpired {
                    match self
                        .state
                        .authenticator()
                        .authenticate_expired(&token, &cancel)
                        .await
                    {
                        Ok(principal) => principal,
                        Err(Failure::Unavailable) => {
                            self.state.metrics().observe(Outcome::Unavailable);
                            return Err(Reason::AuthKeysUnavailable.status());
                        }
                        Err(Failure::Cancelled) => {
                            return Err(Status::cancelled("The call is cancelled."));
                        }
                        Err(Failure::Rejected(_)) => None,
                    }
                } else {
                    None
                };
                self.state.metrics().observe(if expired.is_some() {
                    Outcome::Expired
                } else {
                    Outcome::Ignored
                });
                if let Some(expired) = expired {
                    request.extensions_mut().insert(ExpiredPrincipal(expired));
                }
                // Проблемный токен не должен уехать в исходящие вызовы по цепочке.
                drop_auth_headers(request, self.state.config().header_names());
                tracing::debug!(
                    method,
                    reason = reason.as_str(),
                    "optional authentication: the token is ignored"
                );
                Ok(())
            }
            Err(Failure::Rejected(reason)) => {
                self.state.metrics().validation(seconds);
                self.state.metrics().observe(Outcome::Rejected);
                if mode == SurfaceMode::Shadow {
                    tracing::warn!(
                        method,
                        reason = reason.as_str(),
                        "Shadow mode: the call would be rejected."
                    );
                    return Ok(());
                }
                Err(reason.status())
            }
        }
    }
}

impl GrpcGuard {
    /// Метод со step-up: токен обязателен на любой поверхности, кроме `off`; после проверки
    /// требуется свежая повторная аутентификация.
    async fn step_up(
        &self,
        request: &mut Request<Body>,
        mode: SurfaceMode,
        method: &str,
        token: Option<String>,
        cancel: &CancellationToken,
    ) -> Result<(), Status> {
        let Some(token) = token else {
            self.state.metrics().observe(Outcome::Rejected);
            return match mode {
                SurfaceMode::Shadow => {
                    tracing::warn!(
                        method,
                        "Shadow mode: the call would be rejected with AUTH_HEADER_MISSING."
                    );
                    Ok(())
                }
                _ => Err(Reason::AuthHeaderMissing.status()),
            };
        };
        let started = Instant::now();
        let principal = match self
            .state
            .authenticator()
            .authenticate(&token, cancel)
            .await
        {
            Ok(principal) => principal,
            Err(Failure::Unavailable) => {
                self.state
                    .metrics()
                    .validation(started.elapsed().as_secs_f64());
                self.state.metrics().observe(Outcome::Unavailable);
                if mode == SurfaceMode::Shadow {
                    tracing::warn!(
                        method,
                        "Shadow mode: the call would be rejected with AUTH_KEYS_UNAVAILABLE."
                    );
                    return Ok(());
                }
                return Err(Reason::AuthKeysUnavailable.status());
            }
            Err(Failure::Cancelled) => return Err(Status::cancelled("The call is cancelled.")),
            Err(Failure::Rejected(reason)) => {
                self.state
                    .metrics()
                    .validation(started.elapsed().as_secs_f64());
                self.state.metrics().observe(Outcome::Rejected);
                if mode == SurfaceMode::Shadow {
                    tracing::warn!(
                        method,
                        reason = reason.as_str(),
                        "Shadow mode: the call would be rejected."
                    );
                    return Ok(());
                }
                return Err(reason.status());
            }
        };
        self.state
            .metrics()
            .validation(started.elapsed().as_secs_f64());
        match self.state.check_step_up(&principal, method) {
            Ok(()) => {
                self.state.metrics().observe(Outcome::Ok);
                request.extensions_mut().insert(principal);
                Ok(())
            }
            Err(reason) => {
                self.state
                    .metrics()
                    .observe(if reason == Reason::StepUpRequired {
                        Outcome::StepUpRequired
                    } else {
                        Outcome::Rejected
                    });
                if mode == SurfaceMode::Shadow {
                    tracing::warn!(
                        method,
                        reason = reason.as_str(),
                        "Shadow mode: the call would be rejected."
                    );
                    request.extensions_mut().insert(principal);
                    return Ok(());
                }
                Err(reason.status())
            }
        }
    }
}

/// Убрать заголовки с токеном из запроса: они не должны уехать дальше по цепочке.
fn drop_auth_headers(request: &mut Request<Body>, names: &[String]) {
    for name in names {
        request.headers_mut().remove(name.as_str());
    }
}
