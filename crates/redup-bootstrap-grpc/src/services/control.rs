//! Служба `redup.bootstrap.v1.Control`: остановка, журнал, память и диагностика инстанса.

use std::sync::Arc;

use tonic::{Request, Response, Status};

use super::{ControlProvider, LogStream};
use crate::call_context::CallContext;
use crate::contracts::redup::bootstrap::v1::{
    ChangeGlobalLoggingCommand, ConsumeLogsParams, DumpFilter, DumpedRequest, HaltCommand,
    LogMessage, MemoryDiagnosticsRequest, MemoryInfo, NetworkRequestRequest,
    NetworkRequestResponse, NetworkTrafficRequest, NetworkTrafficResponse, control_server,
};
use crate::diagnostics::{TrafficPayloads, request_headers};
use crate::trailers::ResponseTrailers;

/// Тип потока метода `ConsumeLogs` в сгенерированном трейте.
type BoxStream<T> =
    std::pin::Pin<Box<dyn futures_core::Stream<Item = Result<T, Status>> + Send + 'static>>;

/// Служба управления инстансом.
pub struct ControlService {
    provider: Arc<dyn ControlProvider>,
    traffic: TrafficPayloads,
}

/// Сервер службы `Control` с провайдером `provider`.
pub(crate) fn server(
    provider: Arc<dyn ControlProvider>,
) -> control_server::ControlServer<ControlService> {
    control_server::ControlServer::new(ControlService {
        provider,
        traffic: TrafficPayloads::new(),
    })
}

#[tonic::async_trait]
impl control_server::Control for ControlService {
    async fn halt(&self, request: Request<HaltCommand>) -> Result<Response<()>, Status> {
        self.provider.halt(request.into_inner())?;
        Ok(Response::new(()))
    }

    async fn consume_logs(
        &self,
        request: Request<ConsumeLogsParams>,
    ) -> Result<Response<BoxStream<LogMessage>>, Status> {
        let min_level = request.into_inner().min_log_level();
        let stream: LogStream = self.provider.logs(min_level);
        Ok(Response::new(stream))
    }

    async fn change_global_logging(
        &self,
        request: Request<ChangeGlobalLoggingCommand>,
    ) -> Result<Response<()>, Status> {
        self.provider.change_logging(request.into_inner())?;
        Ok(Response::new(()))
    }

    async fn memory_diagnostics(
        &self,
        request: Request<MemoryDiagnosticsRequest>,
    ) -> Result<Response<MemoryInfo>, Status> {
        let request = request.into_inner();
        let collect = request.collect;
        let mut info = self.provider.memory(request);
        if collect {
            // Освобождение памяти обходит арены аллокатора под локами: уводим его с потока
            // исполнения, чтобы не задерживать остальные вызовы.
            let provider = Arc::clone(&self.provider);
            match tokio::task::spawn_blocking(move || provider.collect_memory()).await {
                Ok(Some(collection)) => info.current_collection = Some(collection),
                Ok(None) => {
                    tracing::debug!(
                        "the memory collection is skipped: the allocator does not support it"
                    );
                }
                Err(error) => {
                    return Err(Status::internal(format!(
                        "the memory collection failed: {error}"
                    )));
                }
            }
        }
        Ok(Response::new(info))
    }

    async fn dump_requests(
        &self,
        request: Request<DumpFilter>,
    ) -> Result<Response<BoxStream<DumpedRequest>>, Status> {
        let stream = self.provider.dump_requests(request.into_inner())?;
        Ok(Response::new(stream))
    }

    async fn network_traffic_diagnostics(
        &self,
        request: Request<NetworkTrafficRequest>,
    ) -> Result<Response<NetworkTrafficResponse>, Status> {
        let request = request.into_inner();
        let outgoing_payload = match request.outgoing_payload {
            None => request.incoming_payload,
            Some(properties) => self
                .traffic
                .payload(properties.size, properties.compressible)?
                .to_vec(),
        };
        Ok(Response::new(NetworkTrafficResponse { outgoing_payload }))
    }

    async fn network_request_diagnostics(
        &self,
        request: Request<NetworkRequestRequest>,
    ) -> Result<Response<NetworkRequestResponse>, Status> {
        let headers = request_headers(request.metadata());
        let context = request
            .extensions()
            .get::<CallContext>()
            .cloned()
            .ok_or_else(|| Status::internal("The call context is missing."))?;
        let outcome = self
            .provider
            .network_request_diagnostics(request.into_inner(), headers, context)
            .await?;
        let mut response = Response::new(outcome.response);
        if !outcome.trails.is_empty() {
            response
                .extensions_mut()
                .insert(ResponseTrailers::new(outcome.trails));
        }
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use std::collections::BTreeMap;

    use async_trait::async_trait;
    use prost_types::Duration as ProtoDuration;
    use tonic::{Request, Status};

    use super::{ControlProvider, ControlService, LogStream};
    use crate::call_context::CallContext;
    use crate::contracts::redup::bootstrap::v1::control_server::Control as _;
    use crate::contracts::redup::bootstrap::v1::{
        ChangeGlobalLoggingCommand, DumpFilter, HaltCommand, LogLevel, MemoryDiagnosticsRequest,
        MemoryInfo, NetworkRequestRequest, memory_info,
    };
    use crate::diagnostics::{NetworkOutcome, TrafficPayloads};
    use crate::services::DumpStream;

    /// Провайдер с заданным результатом освобождения памяти.
    struct FakeControl {
        collection: Option<memory_info::CollectResult>,
    }

    #[async_trait]
    impl ControlProvider for FakeControl {
        fn halt(&self, _command: HaltCommand) -> Result<(), Status> {
            Ok(())
        }

        fn change_logging(&self, _command: ChangeGlobalLoggingCommand) -> Result<(), Status> {
            Ok(())
        }

        fn memory(&self, _request: MemoryDiagnosticsRequest) -> MemoryInfo {
            MemoryInfo {
                working_set: 1024,
                ..MemoryInfo::default()
            }
        }

        fn collect_memory(&self) -> Option<memory_info::CollectResult> {
            self.collection
        }

        fn logs(&self, _min_level: LogLevel) -> LogStream {
            Box::pin(tokio_stream::empty())
        }

        fn dump_requests(&self, _filter: DumpFilter) -> Result<DumpStream, Status> {
            Ok(Box::pin(tokio_stream::empty()))
        }

        async fn network_request_diagnostics(
            &self,
            _request: NetworkRequestRequest,
            _headers: BTreeMap<String, String>,
            _context: CallContext,
        ) -> Result<NetworkOutcome, Status> {
            Err(Status::unimplemented(
                "the network diagnostics are not used",
            ))
        }
    }

    /// Служба управления с провайдером, возвращающим `collection`.
    fn service(collection: Option<memory_info::CollectResult>) -> ControlService {
        ControlService {
            provider: std::sync::Arc::new(FakeControl { collection }),
            traffic: TrafficPayloads::new(),
        }
    }

    /// Образец результата освобождения памяти.
    fn sample_collection() -> memory_info::CollectResult {
        memory_info::CollectResult {
            collected: 4096,
            elapsed: Some(ProtoDuration {
                seconds: 0,
                nanos: 125_000,
            }),
        }
    }

    #[tokio::test]
    async fn requested_collection_is_reported() {
        let expected = sample_collection();
        let service = service(Some(expected));
        let info = service
            .memory_diagnostics(Request::new(MemoryDiagnosticsRequest { collect: true }))
            .await
            .expect("the diagnostics are served")
            .into_inner();
        assert_eq!(info.current_collection, Some(expected));
        assert_eq!(info.working_set, 1024);
    }

    #[tokio::test]
    async fn collection_is_absent_when_not_requested() {
        let service = service(Some(sample_collection()));
        let info = service
            .memory_diagnostics(Request::new(MemoryDiagnosticsRequest { collect: false }))
            .await
            .expect("the diagnostics are served")
            .into_inner();
        assert!(info.current_collection.is_none());
    }

    #[tokio::test]
    async fn unsupported_collection_leaves_the_field_empty() {
        let service = service(None);
        let info = service
            .memory_diagnostics(Request::new(MemoryDiagnosticsRequest { collect: true }))
            .await
            .expect("the diagnostics are served")
            .into_inner();
        assert!(info.current_collection.is_none());
    }
}
