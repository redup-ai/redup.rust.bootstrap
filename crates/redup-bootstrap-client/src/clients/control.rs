//! Клиент `redup.bootstrap.v1.Control`.

use prost::Message as _;
use redup_bootstrap_grpc::CallContext;
use tonic::Request;
use tonic::transport::Channel;

use super::{clients, pick};
use crate::error::ClientError;
use crate::factory::{Calls, Settings};
use crate::stream::GuardedStream;
use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::control_client::ControlClient as Generated;
use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::{
    ChangeGlobalLoggingCommand, ConsumeLogsParams, HaltCommand, LogLevel, LogMessage,
    MemoryDiagnosticsRequest, MemoryInfo,
};

/// Путь метода остановки.
const HALT: &str = "/redup.bootstrap.v1.Control/Halt";
/// Путь метода смены настроек журнала.
const CHANGE_LOGGING: &str = "/redup.bootstrap.v1.Control/ChangeGlobalLogging";
/// Путь метода диагностики памяти.
const MEMORY: &str = "/redup.bootstrap.v1.Control/MemoryDiagnostics";
/// Путь метода потока журнала.
const CONSUME_LOGS: &str = "/redup.bootstrap.v1.Control/ConsumeLogs";

/// Клиент управления инстансом.
pub struct ControlClient {
    calls: Calls,
    plain: Generated<Channel>,
    compressed: Option<Generated<Channel>>,
    settings: std::sync::Arc<Settings>,
}

impl ControlClient {
    pub(crate) fn new(calls: Calls, channel: Channel) -> Self {
        let (plain, compressed, settings) = clients!(Generated<Channel>, calls, channel);
        Self {
            calls,
            plain,
            compressed,
            settings,
        }
    }

    /// Остановить инстанс.
    ///
    /// # Ошибки
    ///
    /// Несовместимые параметры команды — `INVALID_ARGUMENT`; защита памяти не взведена —
    /// `FAILED_PRECONDITION`.
    pub async fn halt(
        &mut self,
        context: &CallContext,
        command: HaltCommand,
    ) -> Result<(), ClientError> {
        let calls = self.calls.clone();
        let size = command.encoded_len();
        let (request, timeout, trace) = calls.prepare(Request::new(command), context, false);
        let inner = pick(&mut self.plain, &mut self.compressed, &self.settings, size);
        calls
            .unary(HALT, context, timeout, trace, inner.halt(request))
            .await?;
        Ok(())
    }

    /// Сменить уровень и формат журнала на ходу.
    pub async fn change_global_logging(
        &mut self,
        context: &CallContext,
        command: ChangeGlobalLoggingCommand,
    ) -> Result<(), ClientError> {
        let calls = self.calls.clone();
        let size = command.encoded_len();
        let (request, timeout, trace) = calls.prepare(Request::new(command), context, false);
        let inner = pick(&mut self.plain, &mut self.compressed, &self.settings, size);
        calls
            .unary(
                CHANGE_LOGGING,
                context,
                timeout,
                trace,
                inner.change_global_logging(request),
            )
            .await?;
        Ok(())
    }

    /// Состояние памяти процесса.
    pub async fn memory_diagnostics(
        &mut self,
        context: &CallContext,
        request_message: MemoryDiagnosticsRequest,
    ) -> Result<MemoryInfo, ClientError> {
        let calls = self.calls.clone();
        let size = request_message.encoded_len();
        let (request, timeout, trace) =
            calls.prepare(Request::new(request_message), context, false);
        let inner = pick(&mut self.plain, &mut self.compressed, &self.settings, size);
        let response = calls
            .unary(
                MEMORY,
                context,
                timeout,
                trace,
                inner.memory_diagnostics(request),
            )
            .await?;
        Ok(response.into_inner())
    }

    /// Поток сообщений журнала уровня не ниже `min_level`.
    pub async fn consume_logs(
        &mut self,
        context: &CallContext,
        min_level: LogLevel,
    ) -> Result<GuardedStream<tonic::Streaming<LogMessage>>, ClientError> {
        let calls = self.calls.clone();
        let request = ConsumeLogsParams {
            min_log_level: min_level as i32,
        };
        let (request, timeout, trace) = calls.prepare(Request::new(request), context, true);
        let inner = pick(&mut self.plain, &mut self.compressed, &self.settings, 0);
        calls
            .streaming(
                CONSUME_LOGS,
                context,
                timeout,
                trace,
                inner.consume_logs(request),
            )
            .await
    }
}
