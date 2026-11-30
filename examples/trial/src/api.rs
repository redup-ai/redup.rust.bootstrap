//! Модуль прикладной gRPC-службы: привязывает контракт к общему серверу.

use redup_abstractions::Phase;
use redup_bootstrap::{
    Context, DependencyRole, Link, Module, ModuleError, NoSettings, async_trait,
};
use redup_bootstrap_mcp::McpCatalog;
use redup_bootstrap_sql::SqlModule;

use crate::contract::{TrialService, generated};

/// Связи эталонной службы: каталог инструментов MCP и необязательная база.
pub struct ApiArgs {
    /// Каталог инструментов MCP.
    pub mcp: McpCatalog,
    /// База службы; пустая ссылка — секции `sql` нет.
    pub sql: Link<SqlModule>,
}

/// Модуль эталонной gRPC-службы.
pub struct Api {
    _clients: redup_bootstrap::client::ClientFactory,
}

#[async_trait]
impl Module for Api {
    const NAME: &'static str = "Api";
    type Config = NoSettings;
    type Args = ApiArgs;

    async fn create(
        _: NoSettings,
        args: ApiArgs,
        ctx: &mut Context<'_>,
    ) -> Result<Self, ModuleError> {
        let clients = ctx.clients().clone();
        let database = args.sql.get().cloned();
        let health = ctx.health();
        if let Some(sql) = &database {
            health.track(sql.dependency(), DependencyRole::Critical);
        }
        let grpc = ctx.grpc();
        grpc.bind(generated::trial_server::TrialServer::new(
            TrialService::new(clients.clone(), database),
        ))?;
        args.mcp.bind(
            "trial",
            generated::manifests::trial::TOOLS,
            generated::manifests::FIELD_FORMATS,
        );
        health.set(Phase::Serving);
        Ok(Self { _clients: clients })
    }
}
