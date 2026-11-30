//! Клиент `redup.bootstrap.v1.Control`.

use prost::Message as _;
use redup_bootstrap_grpc::{CallContext, above_threshold};
use tonic::Request;
use tonic::codec::CompressionEncoding;
use tonic::transport::Channel;

use super::{clients, pick};
use crate::error::ClientError;
use crate::factory::{Calls, Settings};
use crate::network::NetworkDiagnostics;
use crate::stream::GuardedStream;
use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::control_client::ControlClient as Generated;
use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::{
    ChangeGlobalLoggingCommand, ConsumeLogsParams, DumpFilter, DumpedRequest, HaltCommand,
    LogLevel, LogMessage, MemoryDiagnosticsRequest, MemoryInfo, NetworkRequestRequest,
    NetworkRequestResponse, NetworkTrafficRequest, NetworkTrafficResponse,
};

/// Путь метода остановки.
const HALT: &str = "/redup.bootstrap.v1.Control/Halt";
/// Путь метода смены настроек журнала.
const CHANGE_LOGGING: &str = "/redup.bootstrap.v1.Control/ChangeGlobalLogging";
/// Путь метода диагностики памяти.
const MEMORY: &str = "/redup.bootstrap.v1.Control/MemoryDiagnostics";
/// Путь метода потока журнала.
const CONSUME_LOGS: &str = "/redup.bootstrap.v1.Control/ConsumeLogs";
/// Путь метода выдачи запросов.
const DUMP: &str = "/redup.bootstrap.v1.Control/DumpRequests";
/// Путь метода проверки трафика.
const TRAFFIC: &str = "/redup.bootstrap.v1.Control/NetworkTrafficDiagnostics";
/// Путь метода проверки прохождения запроса.
const REQUEST: &str = "/redup.bootstrap.v1.Control/NetworkRequestDiagnostics";

/// Клиент управления инстансом.
pub struct ControlClient {
    calls: Calls,
    plain: Generated<Channel>,
    compressed: Option<Generated<Channel>>,
    channel: Channel,
    settings: std::sync::Arc<Settings>,
}

impl ControlClient {
    pub(crate) fn new(calls: Calls, channel: Channel) -> Self {
        let raw = channel.clone();
        let (plain, compressed, settings) = clients!(Generated<Channel>, calls, channel);
        Self {
            calls,
            plain,
            compressed,
            channel: raw,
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

    /// Поток записей о запросах, отобранных фильтром.
    pub async fn dump_requests(
        &mut self,
        context: &CallContext,
        filter: DumpFilter,
    ) -> Result<GuardedStream<tonic::Streaming<DumpedRequest>>, ClientError> {
        let calls = self.calls.clone();
        let size = filter.encoded_len();
        let (request, timeout, trace) = calls.prepare(Request::new(filter), context, true);
        let inner = pick(&mut self.plain, &mut self.compressed, &self.settings, size);
        calls
            .streaming(DUMP, context, timeout, trace, inner.dump_requests(request))
            .await
    }

    /// Проверить прохождение нагрузки: вернуть ответ с заданными свойствами.
    pub async fn network_traffic_diagnostics(
        &mut self,
        context: &CallContext,
        request_message: NetworkTrafficRequest,
    ) -> Result<NetworkTrafficResponse, ClientError> {
        let calls = self.calls.clone();
        let size = request_message.encoded_len();
        let (request, timeout, trace) =
            calls.prepare(Request::new(request_message), context, false);
        let inner = pick(&mut self.plain, &mut self.compressed, &self.settings, size);
        let response = calls
            .unary(
                TRAFFIC,
                context,
                timeout,
                trace,
                inner.network_traffic_diagnostics(request),
            )
            .await?;
        Ok(response.into_inner())
    }

    /// Проверить прохождение запроса по цепочке адресов.
    pub async fn network_request_diagnostics(
        &mut self,
        context: &CallContext,
        request_message: NetworkRequestRequest,
    ) -> Result<NetworkRequestResponse, ClientError> {
        Ok(self
            .network_request_diagnostics_response(context, request_message)
            .await?
            .into_inner())
    }

    /// Проверить прохождение запроса и вернуть метаданные ответа.
    ///
    /// Метаданные включают заголовки и трейлеры: транспорт склеивает их в один набор.
    pub async fn network_request_diagnostics_response(
        &mut self,
        context: &CallContext,
        request_message: NetworkRequestRequest,
    ) -> Result<tonic::Response<NetworkRequestResponse>, ClientError> {
        let calls = self.calls.clone();
        let size = request_message.encoded_len();
        let (request, timeout, trace) =
            calls.prepare(Request::new(request_message), context, false);
        let inner = pick(&mut self.plain, &mut self.compressed, &self.settings, size);
        calls
            .unary(
                REQUEST,
                context,
                timeout,
                trace,
                inner.network_request_diagnostics(request),
            )
            .await
    }

    /// Проверить прохождение запроса, разделив заголовки и трейлеры ответа.
    ///
    /// Обычный вызов склеивает их в метаданные ответа. Здесь нужен низкоуровневый вызов: только
    /// он отдаёт трейлеры отдельно.
    pub async fn network_request_diagnostics_parts(
        &mut self,
        context: &CallContext,
        request_message: NetworkRequestRequest,
    ) -> Result<NetworkDiagnostics, ClientError> {
        let calls = self.calls.clone();
        let size = request_message.encoded_len();
        let (request, timeout, trace) =
            calls.prepare(Request::new(request_message), context, false);
        let mut grpc = tonic::client::Grpc::new(self.channel.clone())
            .accept_compressed(CompressionEncoding::Gzip)
            .accept_compressed(CompressionEncoding::Deflate);
        let threshold = usize::try_from(self.settings.compression_threshold).unwrap_or(usize::MAX);
        if self.settings.compression.client_requests() && above_threshold(size, threshold) {
            grpc = grpc.send_compressed(CompressionEncoding::Gzip);
        }
        let codec =
            tonic_prost::ProstCodec::<NetworkRequestRequest, NetworkRequestResponse>::default();
        let path = REQUEST
            .parse()
            .map_err(|error: tonic::codegen::http::uri::InvalidUri| {
                ClientError::from(tonic::Status::internal(format!(
                    "The method path is invalid: {error}"
                )))
            })?;
        let response = calls
            .unary(REQUEST, context, timeout, trace, async move {
                grpc.ready()
                    .await
                    .map_err(|error| tonic::Status::unavailable(error.to_string()))?;
                grpc.streaming(request.map(tokio_stream::once), path, codec)
                    .await
            })
            .await?;
        let (headers, mut body, _extensions) = response.into_parts();
        let message = body
            .message()
            .await
            .map_err(ClientError::from)?
            .ok_or_else(|| {
                ClientError::from(tonic::Status::internal("The response message is missing."))
            })?;
        let trailers = body
            .trailers()
            .await
            .map_err(ClientError::from)?
            .unwrap_or_default();
        Ok(NetworkDiagnostics {
            response: message,
            headers,
            trailers,
        })
    }
}
