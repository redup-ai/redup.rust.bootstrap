//! Служба `redup.bootstrap.v1.Info`: состояние инстанса для программ.

use std::sync::Arc;

use tonic::{Request, Response, Status};

use super::InfoProvider;
use crate::contracts::redup::bootstrap::v1::{InstanceInfo, info_server};

/// Служба сведений об инстансе.
pub struct InfoService {
    provider: Arc<dyn InfoProvider>,
}

/// Сервер службы `Info` с провайдером `provider`.
pub(crate) fn server(provider: Arc<dyn InfoProvider>) -> info_server::InfoServer<InfoService> {
    info_server::InfoServer::new(InfoService { provider })
}

#[tonic::async_trait]
impl info_server::Info for InfoService {
    async fn explain(&self, _request: Request<()>) -> Result<Response<InstanceInfo>, Status> {
        Ok(Response::new(self.provider.instance_info()))
    }
}
