//! Клиент `grpc.health.v1.Health`.

use prost::Message as _;
use redup_bootstrap_grpc::CallContext;
use tonic::Request;
use tonic::transport::Channel;

use super::{clients, pick};
use crate::error::ClientError;
use crate::factory::{Calls, Settings};
use crate::stream::GuardedStream;
use redup_bootstrap_grpc::contracts::grpc::health::v1::health_client::HealthClient as Generated;
use redup_bootstrap_grpc::contracts::grpc::health::v1::{HealthCheckRequest, HealthCheckResponse};

/// Путь метода проверки состояния.
const CHECK: &str = "/grpc.health.v1.Health/Check";
/// Путь метода наблюдения за состоянием.
const WATCH: &str = "/grpc.health.v1.Health/Watch";

/// Клиент проверки состояния соседа.
pub struct HealthClient {
    calls: Calls,
    plain: Generated<Channel>,
    compressed: Option<Generated<Channel>>,
    settings: std::sync::Arc<Settings>,
}

impl HealthClient {
    pub(crate) fn new(calls: Calls, channel: Channel) -> Self {
        let (plain, compressed, settings) = clients!(Generated<Channel>, calls, channel);
        Self {
            calls,
            plain,
            compressed,
            settings,
        }
    }

    /// Состояние службы `service` по имени.
    ///
    /// # Ошибки
    ///
    /// Неизвестное имя — `NOT_FOUND`; сосед недоступен — `UNAVAILABLE`.
    pub async fn check(
        &mut self,
        context: &CallContext,
        service: impl Into<String>,
    ) -> Result<HealthCheckResponse, ClientError> {
        Ok(self.check_response(context, service).await?.into_inner())
    }

    /// Состояние службы вместе с метаданными ответа.
    ///
    /// Метаданные включают заголовки и трейлеры: транспорт склеивает их в один набор.
    ///
    /// # Ошибки
    ///
    /// Неизвестное имя — `NOT_FOUND`; сосед недоступен — `UNAVAILABLE`.
    pub async fn check_response(
        &mut self,
        context: &CallContext,
        service: impl Into<String>,
    ) -> Result<tonic::Response<HealthCheckResponse>, ClientError> {
        let calls = self.calls.clone();
        let message = HealthCheckRequest {
            service: service.into(),
        };
        let size = message.encoded_len();
        let (request, timeout, trace) = calls.prepare(Request::new(message), context, false);
        let inner = pick(&mut self.plain, &mut self.compressed, &self.settings, size);
        calls
            .unary(CHECK, context, timeout, trace, inner.check(request))
            .await
    }

    /// Наблюдение за состоянием службы `service`: первое сообщение — текущее состояние.
    ///
    /// # Ошибки
    ///
    /// Неизвестное имя — `SERVICE_UNKNOWN` в первом сообщении, поток не обрывается.
    pub async fn watch(
        &mut self,
        context: &CallContext,
        service: impl Into<String>,
    ) -> Result<GuardedStream<tonic::Streaming<HealthCheckResponse>>, ClientError> {
        let calls = self.calls.clone();
        let request = HealthCheckRequest {
            service: service.into(),
        };
        let (request, timeout, trace) = calls.prepare(Request::new(request), context, true);
        let inner = pick(&mut self.plain, &mut self.compressed, &self.settings, 0);
        calls
            .streaming(WATCH, context, timeout, trace, inner.watch(request))
            .await
    }
}
