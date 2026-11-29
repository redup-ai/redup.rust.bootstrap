//! Служба `redup.bootstrap.v1.Control`: остановка, журнал и память инстанса.

use std::sync::Arc;

use tonic::{Request, Response, Status};

use super::{ControlProvider, LogStream};
use crate::contracts::redup::bootstrap::v1::{
    ChangeGlobalLoggingCommand, ConsumeLogsParams, HaltCommand, LogMessage,
    MemoryDiagnosticsRequest, MemoryInfo, control_server,
};

/// Тип потока метода `ConsumeLogs` в сгенерированном трейте.
type BoxStream<T> =
    std::pin::Pin<Box<dyn futures_core::Stream<Item = Result<T, Status>> + Send + 'static>>;

/// Служба управления инстансом.
pub struct ControlService {
    provider: Arc<dyn ControlProvider>,
}

/// Сервер службы `Control` с провайдером `provider`.
pub(crate) fn server(
    provider: Arc<dyn ControlProvider>,
) -> control_server::ControlServer<ControlService> {
    control_server::ControlServer::new(ControlService { provider })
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
}
