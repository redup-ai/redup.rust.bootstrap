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
        Ok(Response::new(self.provider.memory(request.into_inner())))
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
