//! Служба `grpc.health.v1.Health`: состояние инстанса, модулей и gRPC-служб.

use std::pin::Pin;
use std::sync::Arc;

use futures_core::Stream;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Request, Response, Status};

use super::HealthProvider;
use crate::contracts::grpc::health::v1::health_check_response::ServingStatus;
use crate::contracts::grpc::health::v1::{
    HealthCheckRequest, HealthCheckResponse, HealthListRequest, HealthListResponse, health_server,
};

/// Тип потока метода `Watch` в сгенерированном трейте.
type BoxStream<T> = Pin<Box<dyn Stream<Item = Result<T, Status>> + Send + 'static>>;

/// Служба проверки состояния.
pub struct HealthService {
    provider: Arc<dyn HealthProvider>,
}

/// Сервер службы `Health` с провайдером `provider`.
pub(crate) fn server(
    provider: Arc<dyn HealthProvider>,
) -> health_server::HealthServer<HealthService> {
    health_server::HealthServer::new(HealthService { provider })
}

impl HealthService {
    /// Состояние по имени: `None` — имя неизвестно.
    fn status(&self, name: &str) -> Option<ServingStatus> {
        self.provider.status(name)
    }
}

#[tonic::async_trait]
impl health_server::Health for HealthService {
    async fn check(
        &self,
        request: Request<HealthCheckRequest>,
    ) -> Result<Response<HealthCheckResponse>, Status> {
        let name = request.into_inner().service;
        match self.status(&name) {
            Some(status) => Ok(Response::new(HealthCheckResponse {
                status: status as i32,
            })),
            None => Err(Status::not_found(format!(
                "the service '{name}' is unknown"
            ))),
        }
    }

    async fn list(
        &self,
        _request: Request<HealthListRequest>,
    ) -> Result<Response<HealthListResponse>, Status> {
        let mut statuses = std::collections::HashMap::new();
        for name in self.provider.names() {
            let status = self.status(&name).unwrap_or(ServingStatus::ServiceUnknown) as i32;
            statuses.insert(name, HealthCheckResponse { status });
        }
        Ok(Response::new(HealthListResponse { statuses }))
    }

    async fn watch(
        &self,
        request: Request<HealthCheckRequest>,
    ) -> Result<Response<BoxStream<HealthCheckResponse>>, Status> {
        let name = request.into_inner().service;
        let provider = Arc::clone(&self.provider);
        let mut changes = provider.subscribe();
        let (sender, receiver) = mpsc::channel(8);
        tokio::spawn(async move {
            // Внешний `None` — состояние ещё не отправлялось: неизвестное имя тоже получает
            // `SERVICE_UNKNOWN` первым сообщением.
            let mut last: Option<Option<ServingStatus>> = None;
            loop {
                let current = provider.status(&name);
                if last != Some(current) {
                    let status = current.unwrap_or(ServingStatus::ServiceUnknown);
                    if sender
                        .send(Ok(HealthCheckResponse {
                            status: status as i32,
                        }))
                        .await
                        .is_err()
                    {
                        return;
                    }
                    last = Some(current);
                }
                if changes.changed().await.is_err() {
                    return;
                }
            }
        });
        Ok(Response::new(Box::pin(ReceiverStream::new(receiver))))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use futures_util::StreamExt as _;
    use tokio::sync::watch;
    use tonic::Request;

    use super::{HealthProvider, HealthService};
    use crate::contracts::grpc::health::v1::HealthCheckRequest;
    use crate::contracts::grpc::health::v1::health_check_response::ServingStatus;
    use crate::contracts::grpc::health::v1::health_server::Health as _;

    pub(super) struct Fake {
        pub(super) changes: watch::Sender<u64>,
    }

    impl HealthProvider for Fake {
        fn status(&self, name: &str) -> Option<ServingStatus> {
            (name == "trial").then_some(ServingStatus::Serving)
        }

        fn names(&self) -> Vec<String> {
            vec!["trial".to_owned()]
        }

        fn subscribe(&self) -> watch::Receiver<u64> {
            self.changes.subscribe()
        }
    }

    #[tokio::test]
    async fn watch_sends_the_current_status_at_once() {
        let (changes, _) = watch::channel(0);
        let service = HealthService {
            provider: Arc::new(Fake { changes }),
        };
        let mut stream = service
            .watch(Request::new(HealthCheckRequest {
                service: "trial".to_owned(),
            }))
            .await
            .expect("the stream is open")
            .into_inner();
        let message = tokio::time::timeout(Duration::from_secs(1), stream.next())
            .await
            .expect("the first message comes at once")
            .expect("the stream is not empty")
            .expect("the message is not an error");
        assert_eq!(message.status, ServingStatus::Serving as i32);
    }

    #[tokio::test]
    async fn watch_reports_an_unknown_name_without_closing() {
        let (changes, _) = watch::channel(0);
        let service = HealthService {
            provider: Arc::new(Fake { changes }),
        };
        let mut stream = service
            .watch(Request::new(HealthCheckRequest {
                service: "unknown".to_owned(),
            }))
            .await
            .expect("the stream is open")
            .into_inner();
        let message = tokio::time::timeout(Duration::from_secs(1), stream.next())
            .await
            .expect("the first message comes at once")
            .expect("the stream is not empty")
            .expect("the message is not an error");
        assert_eq!(message.status, ServingStatus::ServiceUnknown as i32);
        // Поток остаётся открытым: следующего сообщения нет, но и завершения нет.
        assert!(
            tokio::time::timeout(Duration::from_millis(50), stream.next())
                .await
                .is_err()
        );
    }
}
