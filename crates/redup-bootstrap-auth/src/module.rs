//! Модуль аутентификации: настройки, проверка gRPC-вызовов и защита HTTP-поверхностей.

use std::sync::Arc;

use redup_bootstrap::{Context, Health, Module, ModuleError, Phase, async_trait};
use redup_bootstrap_grpc::Binder;

use crate::config::AuthConfig;
use crate::error::AuthError;
use crate::guard::GrpcGuard;
use crate::http::HttpSurfaceGuard;
use crate::metrics::Metrics;
use crate::rules::Rules;
use crate::state::AuthState;
use crate::surface::AuthSurface;

/// Модуль аутентификации входящих запросов по JWT.
pub struct AuthModule {
    config: AuthConfig,
    state: Arc<AuthState>,
    binder: Binder,
    health: Health,
}

#[async_trait]
impl Module for AuthModule {
    const NAME: &'static str = "Auth";
    type Config = AuthConfig;
    type Args = ();

    async fn create(
        config: AuthConfig,
        (): (),
        ctx: &mut Context<'_>,
    ) -> Result<Self, ModuleError> {
        let metrics = Metrics::new(ctx.meter()).map_err(|error| -> ModuleError {
            Box::new(AuthError::new(format!(
                "the authentication metrics are not created: {error}"
            )))
        })?;
        let state = AuthState::new(config.clone(), metrics)
            .map_err(|error| -> ModuleError { Box::new(AuthError::new(error)) })?;
        let state = Arc::new(state);
        // Правила из конфигурации и уже привязанных служб: маркеры служб, привязанных позже,
        // добавятся в точке запуска, когда сборка модулей закончена.
        let rules = Rules::build(&config, &ctx.grpc().binder().auth())
            .map_err(|error| -> ModuleError { Box::new(AuthError::new(error)) })?;
        state.set_rules(rules);
        ctx.call_guard(Arc::new(GrpcGuard::new(Arc::clone(&state))));
        for surface in [AuthSurface::Mcp, AuthSurface::Rest] {
            ctx.register_surface_guard(
                surface.as_str(),
                Arc::new(HttpSurfaceGuard::new(Arc::clone(&state), surface)),
            )
            .map_err(|error| -> ModuleError { Box::new(AuthError::new(error.to_string())) })?;
        }
        let binder = ctx.grpc().binder().clone();
        let health = ctx.health();
        health.set(Phase::Starting);

        let settings = state.config();
        tracing::info!(
            grpc = settings.surfaces().mode(AuthSurface::Grpc).as_str(),
            transcoding = settings
                .surfaces()
                .mode(AuthSurface::Transcoding)
                .as_str(),
            mcp = settings.surfaces().mode(AuthSurface::Mcp).as_str(),
            rest = settings.surfaces().mode(AuthSurface::Rest).as_str(),
            issuers = ?settings.trusted_issuers(),
            "authentication is enabled"
        );
        if settings.audience().is_none() {
            tracing::warn!(
                "Audience (aud) validation is disabled by configuration. This is a deliberate \
                 relaxation; enable it once identity provider mappers are configured."
            );
        }
        Ok(Self {
            config,
            state,
            binder,
            health,
        })
    }

    async fn start(&self) -> Result<(), ModuleError> {
        let rules = Rules::build(&self.config, &self.binder.auth())
            .map_err(|error| -> ModuleError { Box::new(AuthError::new(error)) })?;
        let (anonymous, optional, step_up) = rules.counts();
        self.state.set_rules(rules);
        self.health.set(Phase::Serving);
        tracing::info!(
            anonymous,
            optional,
            step_up,
            "authentication rules are built"
        );
        Ok(())
    }

    async fn drain(&self) -> Result<(), ModuleError> {
        self.health.set(Phase::NotServing);
        Ok(())
    }

    fn details(&self) -> Vec<(String, String)> {
        let mut details = Vec::new();
        let surfaces = self.state.config().surfaces();
        details.push((
            "surfaces".to_owned(),
            [
                AuthSurface::Grpc,
                AuthSurface::Transcoding,
                AuthSurface::Mcp,
                AuthSurface::Rest,
            ]
            .iter()
            .map(|surface| format!("{}={}", surface.as_str(), surfaces.mode(*surface).as_str()))
            .collect::<Vec<_>>()
            .join(", "),
        ));
        details.push((
            "issuers".to_owned(),
            self.state.config().trusted_issuers().join(", "),
        ));
        let (anonymous, optional, step_up) = self.state.counts();
        details.push(("anonymous".to_owned(), anonymous.to_string()));
        details.push(("optional".to_owned(), optional.to_string()));
        details.push(("stepUp".to_owned(), step_up.to_string()));
        details
    }
}
