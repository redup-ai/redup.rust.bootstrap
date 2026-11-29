//! Клиент `redup.bootstrap.v1.Metrics`.

use prost::Message as _;
use redup_bootstrap_grpc::CallContext;
use tonic::Request;
use tonic::transport::Channel;

use super::{clients, pick};
use crate::error::ClientError;
use crate::factory::{Calls, Settings};
use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::GetMetricsRequest;
use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::metrics_client::MetricsClient as Generated;

/// Путь метода метрик.
const GET_METRICS: &str = "/redup.bootstrap.v1.Metrics/GetMetrics";

/// Клиент метрик инстанса.
pub struct MetricsClient {
    calls: Calls,
    plain: Generated<Channel>,
    compressed: Option<Generated<Channel>>,
    settings: std::sync::Arc<Settings>,
}

impl MetricsClient {
    pub(crate) fn new(calls: Calls, channel: Channel) -> Self {
        let (plain, compressed, settings) = clients!(Generated<Channel>, calls, channel);
        Self {
            calls,
            plain,
            compressed,
            settings,
        }
    }

    /// Текст метрик инстанса в формате Prometheus.
    ///
    /// # Ошибки
    ///
    /// Сосед недоступен — `UNAVAILABLE`.
    pub async fn get_metrics(&mut self, context: &CallContext) -> Result<String, ClientError> {
        let calls = self.calls.clone();
        let message = GetMetricsRequest {};
        let size = message.encoded_len();
        let (request, timeout, trace) = calls.prepare(Request::new(message), context, false);
        let inner = pick(&mut self.plain, &mut self.compressed, &self.settings, size);
        let response = calls
            .unary(
                GET_METRICS,
                context,
                timeout,
                trace,
                inner.get_metrics(request),
            )
            .await?;
        Ok(response.into_inner().text_body)
    }
}
