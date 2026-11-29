//! Служба `redup.bootstrap.v1.Metrics`: текст метрик инстанса.

use std::sync::Arc;

use tonic::{Request, Response, Status};

use super::MetricsProvider;
use crate::contracts::redup::bootstrap::v1::{
    GetMetricsRequest, GetMetricsResponse, metrics_server,
};

/// Служба выдачи метрик.
pub struct MetricsService {
    provider: Arc<dyn MetricsProvider>,
}

/// Сервер службы `Metrics` с провайдером `provider`.
pub(crate) fn server(
    provider: Arc<dyn MetricsProvider>,
) -> metrics_server::MetricsServer<MetricsService> {
    metrics_server::MetricsServer::new(MetricsService { provider })
}

#[tonic::async_trait]
impl metrics_server::Metrics for MetricsService {
    async fn get_metrics(
        &self,
        _request: Request<GetMetricsRequest>,
    ) -> Result<Response<GetMetricsResponse>, Status> {
        Ok(Response::new(GetMetricsResponse {
            text_body: self.provider.metrics_text(),
        }))
    }
}
