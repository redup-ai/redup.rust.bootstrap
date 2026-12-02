//! Инфраструктурные службы gRPC: состояние, сведения, метрики, управление и отражение.
//!
//! Сами службы живут в этом крейте, а данные для них — у инстанса: он реализует провайдеры и
//! привязывает службы одной функцией [`bind_platform`]. Так службы не зависят от ядра, а ядро не
//! знает протокола.

mod control;
mod health;
mod info;
mod metrics;
mod reflection;

use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use futures_core::Stream;
use tonic::Status;

use crate::binder::{BindError, Binder};
use crate::call_context::CallContext;
use crate::contracts::grpc::health::v1::health_check_response::ServingStatus;
use crate::contracts::redup::bootstrap::v1::{
    ChangeGlobalLoggingCommand, DumpFilter, DumpedRequest, HaltCommand, InstanceInfo, LogLevel,
    LogMessage, MemoryDiagnosticsRequest, MemoryInfo, NetworkRequestRequest, memory_info,
};
use crate::diagnostics::NetworkOutcome;

pub use control::ControlService;
pub use health::HealthService;
pub use info::InfoService;
pub use metrics::MetricsService;

/// Поток сообщений журнала для `Control.ConsumeLogs`.
pub type LogStream = Pin<Box<dyn Stream<Item = Result<LogMessage, Status>> + Send + 'static>>;

/// Поток записей для `Control.DumpRequests`.
pub type DumpStream = Pin<Box<dyn Stream<Item = Result<DumpedRequest, Status>> + Send + 'static>>;

/// Состояние службы по имени: пустое имя и `*` — инстанс, `readiness` и `liveness` — пробы,
/// имя модуля и полное имя gRPC-службы.
pub trait HealthProvider: Send + Sync {
    /// Состояние по имени; `None` — имя неизвестно.
    fn status(&self, name: &str) -> Option<ServingStatus>;

    /// Известные имена: инстанс, пробы, модули и службы.
    fn names(&self) -> Vec<String>;

    /// Канал изменений состояния: значение — счётчик перемен.
    fn subscribe(&self) -> tokio::sync::watch::Receiver<u64>;
}

/// Сведения об инстансе для `Info.Explain`.
pub trait InfoProvider: Send + Sync {
    /// Состояние инстанса со всеми модулями.
    fn instance_info(&self) -> InstanceInfo;
}

/// Текст метрик для `Metrics.GetMetrics`.
pub trait MetricsProvider: Send + Sync {
    /// Текст в формате Prometheus.
    fn metrics_text(&self) -> String;
}

/// Управление инстансом для `Control`.
#[async_trait]
pub trait ControlProvider: Send + Sync {
    /// Остановка с задержкой, сообщением и режимом.
    fn halt(&self, command: HaltCommand) -> Result<(), Status>;

    /// Смена уровня и формата журнала на ходу.
    fn change_logging(&self, command: ChangeGlobalLoggingCommand) -> Result<(), Status>;

    /// Состояние памяти процесса.
    fn memory(&self, request: MemoryDiagnosticsRequest) -> MemoryInfo;

    /// Возвращает неиспользуемую память процесса операционной системе.
    ///
    /// `None` — платформа не умеет освобождать память: аллокатор не glibc.
    fn collect_memory(&self) -> Option<memory_info::CollectResult> {
        None
    }

    /// Поток сообщений журнала уровня не ниже `min_level`.
    fn logs(&self, min_level: LogLevel) -> LogStream;

    /// Поток дампов запросов по фильтру.
    ///
    /// # Ошибки
    ///
    /// [`Status`] с кодом `INVALID_ARGUMENT` — фильтр некорректен.
    fn dump_requests(&self, filter: DumpFilter) -> Result<DumpStream, Status>;

    /// Проверка прохождения запроса по цепочке адресов или на текущем узле.
    ///
    /// `headers` — заголовки, дошедшие до этого узла; `context` продолжает цепочку вызовов.
    ///
    /// # Ошибки
    ///
    /// [`Status`] — узел цепочки недоступен либо диагностика просит вернуть ошибку.
    async fn network_request_diagnostics(
        &self,
        request: NetworkRequestRequest,
        headers: BTreeMap<String, String>,
        context: CallContext,
    ) -> Result<NetworkOutcome, Status>;
}

/// Провайдеры инфраструктурных служб инстанса.
pub struct PlatformServices {
    /// Состояние.
    pub health: Arc<dyn HealthProvider>,
    /// Сведения об инстансе.
    pub info: Arc<dyn InfoProvider>,
    /// Метрики.
    pub metrics: Arc<dyn MetricsProvider>,
    /// Управление.
    pub control: Arc<dyn ControlProvider>,
}

/// Ошибка привязки инфраструктурных служб.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatformError {
    /// Служба с таким именем уже привязана.
    Bind(BindError),
    /// Набор дескрипторов не читается или отражение не собралось.
    Reflection(String),
}

impl std::fmt::Display for PlatformError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bind(error) => error.fmt(f),
            Self::Reflection(error) => write!(f, "the gRPC reflection is not built: {error}"),
        }
    }
}

impl std::error::Error for PlatformError {}

impl From<BindError> for PlatformError {
    fn from(error: BindError) -> Self {
        Self::Bind(error)
    }
}

/// Привязать инфраструктурные службы и отражение gRPC к серверу `binder`.
///
/// # Ошибки
///
/// Служба с таким именем уже привязана, либо отражение не собралось из дескрипторов.
pub fn bind_platform(binder: &Binder, services: PlatformServices) -> Result<(), PlatformError> {
    let PlatformServices {
        health,
        info,
        metrics,
        control,
    } = services;
    binder.bind_for("Bootstrap", health::server(health))?;
    binder.bind_for("Bootstrap", info::server(info))?;
    binder.bind_for("Bootstrap", metrics::server(metrics))?;
    binder.bind_for("Bootstrap", control::server(control))?;
    reflection::bind(binder)?;
    Ok(())
}
