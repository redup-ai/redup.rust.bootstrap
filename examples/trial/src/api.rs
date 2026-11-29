//! Модуль прикладной gRPC-службы: привязывает контракт к общему серверу.

use redup_abstractions::Phase;
use redup_bootstrap::{Context, Module, ModuleError, NoSettings, async_trait};

use crate::contract::{DESCRIPTORS, TrialService, generated};

/// Модуль эталонной gRPC-службы.
pub struct Api {
    _clients: redup_bootstrap::client::ClientFactory,
}

#[async_trait]
impl Module for Api {
    const NAME: &'static str = "Api";
    type Config = NoSettings;
    type Args = ();

    async fn create(_: NoSettings, (): (), ctx: &mut Context<'_>) -> Result<Self, ModuleError> {
        let clients = ctx.clients().clone();
        let grpc = ctx.grpc();
        grpc.bind(generated::trial_server::TrialServer::new(
            TrialService::new(clients.clone()),
        ))?;
        grpc.register_descriptors(DESCRIPTORS);
        ctx.health().set(Phase::Serving);
        Ok(Self { _clients: clients })
    }
}
