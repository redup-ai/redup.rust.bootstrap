//! Модуль шлюза MCP: настройки, каталог, поверхность и публикация инструментов.

use std::sync::Arc;

use redup_abstractions::Phase;
use redup_bootstrap::grpc::Binder;
use redup_bootstrap::{Context, Health, Http, Module, ModuleError, async_trait};

use crate::catalog::McpCatalog;
use crate::config::McpConfig;
use crate::error::McpError;
use crate::gateway::{GatewayState, Published};
use crate::metrics::Metrics;
use crate::router;

/// Модуль шлюза MCP.
pub struct McpModule {
    config: McpConfig,
    catalog: McpCatalog,
    binder: Binder,
    http: Http,
    metrics: Metrics,
    state: Arc<GatewayState>,
    enforced: bool,
    health: Health,
}

#[async_trait]
impl Module for McpModule {
    const NAME: &'static str = "Mcp";
    type Config = McpConfig;
    type Args = McpCatalog;

    async fn create(
        config: McpConfig,
        catalog: McpCatalog,
        ctx: &mut Context<'_>,
    ) -> Result<Self, ModuleError> {
        let guard = ctx.surface_guard("mcp");
        let enforced = guard.as_ref().is_some_and(|guard| guard.enforces());
        let binder = ctx.grpc().binder().clone();
        let metrics = Metrics::new(ctx.meter()).map_err(|error| -> ModuleError {
            Box::new(McpError::new(format!(
                "the MCP metrics are not created: {error}"
            )))
        })?;
        let server_name = config
            .server_name()
            .map_or_else(|| ctx.service().name().to_owned(), str::to_owned);
        let server_version = ctx.service().version().to_owned();
        let state = Arc::new(GatewayState::new(
            ctx.in_process(),
            config.call_timeout(),
            server_name,
            server_version,
        ));
        let router = router::build(Arc::clone(&state), &config, ctx.token());
        let router = match &guard {
            Some(guard) => guard.protect(router),
            None => router,
        };
        let http = ctx.http();
        http.surface("MCP", config.host(), config.port(), router)
            .map_err(|error| -> ModuleError { Box::new(error) })?;
        let health = ctx.health();
        health.set(Phase::Starting);
        Ok(Self {
            config,
            catalog,
            binder,
            http,
            metrics,
            state,
            enforced,
            health,
        })
    }

    async fn start(&self) -> Result<(), ModuleError> {
        let enforced = self.enforced;
        let published = Published::build(
            &self.catalog.bindings(),
            &self.binder,
            &self.config,
            &self.metrics,
            enforced,
        )
        .map_err(|error| -> ModuleError { Box::new(error) })?;
        let tools = published.len();
        let groups = published.groups().len();
        self.state.publish(published);
        self.health.set(Phase::Serving);
        if let Some(address) = self.http.address("MCP") {
            tracing::info!(%address, tools, groups, "the MCP gate is up");
        } else {
            tracing::info!(tools, groups, "the MCP gate is up");
        }
        Ok(())
    }

    async fn drain(&self) -> Result<(), ModuleError> {
        self.health.set(Phase::NotServing);
        Ok(())
    }

    fn details(&self) -> Vec<(String, String)> {
        let mut details = Vec::new();
        if let Some(address) = self.http.address("MCP") {
            details.push(("address".to_owned(), address.to_string()));
        }
        if let Some(published) = self.state.published() {
            details.push(("tools".to_owned(), published.len().to_string()));
            details.push(("groups".to_owned(), published.groups().join(", ")));
        }
        details
    }
}
