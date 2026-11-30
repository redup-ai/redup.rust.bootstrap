//! Модуль прикладной gRPC-службы: привязывает контракт к общему серверу.

use redup_abstractions::Phase;
use redup_bootstrap::{Context, Module, ModuleError, NoSettings, async_trait};
use redup_bootstrap_mcp::McpCatalog;

use crate::contract::{TrialService, generated};

/// Модуль эталонной gRPC-службы.
pub struct Api {
    _clients: redup_bootstrap::client::ClientFactory,
}

#[async_trait]
impl Module for Api {
    const NAME: &'static str = "Api";
    type Config = NoSettings;
    type Args = McpCatalog;

    async fn create(
        _: NoSettings,
        mcp: McpCatalog,
        ctx: &mut Context<'_>,
    ) -> Result<Self, ModuleError> {
        let clients = ctx.clients().clone();
        let grpc = ctx.grpc();
        grpc.bind(generated::trial_server::TrialServer::new(
            TrialService::new(clients.clone()),
        ))?;
        mcp.bind(
            "trial",
            generated::manifests::trial::TOOLS,
            generated::manifests::FIELD_FORMATS,
        );
        ctx.health().set(Phase::Serving);
        Ok(Self { _clients: clients })
    }
}
