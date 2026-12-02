//! Ядро платформы: инстанс службы, модули, жизненный цикл и здоровье.
//!
//! Автор службы пишет структуры конфигурации, модули и сборку инстанса, где модули и их связи
//! перечислены явно. Связь передаётся значением: модуль объявляет её типом [`Module::Args`], а
//! сборка передаёт аргументом. Модуль нельзя добавить раньше его поставщика.
//!
//! ```
//! use redup_bootstrap::{
//!     Builder, Context, Module, ModuleError, NoSettings, Service, async_trait,
//! };
//!
//! /// Хранилище.
//! struct Storage;
//!
//! #[async_trait]
//! impl Module for Storage {
//!     const NAME: &'static str = "Storage";
//!     type Config = NoSettings;
//!     type Args = ();
//!
//!     async fn create(
//!         _: NoSettings,
//!         (): (),
//!         ctx: &mut Context<'_>,
//!     ) -> Result<Self, ModuleError> {
//!         ctx.health().set(redup_bootstrap::Phase::Serving);
//!         Ok(Self)
//!     }
//! }
//!
//! /// Доставка: без хранилища не работает и полагается на соседнюю службу.
//! struct Delivery;
//!
//! #[async_trait]
//! impl Module for Delivery {
//!     const NAME: &'static str = "Delivery";
//!     type Config = NoSettings;
//!     type Args = redup_bootstrap::Link<Storage>;
//!
//!     async fn create(
//!         _: NoSettings,
//!         storage: redup_bootstrap::Link<Storage>,
//!         ctx: &mut Context<'_>,
//!     ) -> Result<Self, ModuleError> {
//!         storage.required()?; // поставщик выключен — ошибка сборки
//!         let report = ctx
//!             .dependency("report")
//!             .probe(redup_bootstrap::CustomProbe::new(|attempt| async move {
//!                 attempt.token().cancelled().await;
//!                 Ok(true) // сосед доступен
//!             }))
//!             .start()?;
//!         let health = ctx.health();
//!         health.track(&report, redup_bootstrap::DependencyRole::Critical);
//!         health.set(redup_bootstrap::Phase::Serving);
//!         Ok(Self)
//!     }
//! }
//!
//! # async fn demo(source: &redup_config::Source) -> Result<(), Box<dyn std::error::Error>> {
//! let mut builder = Builder::new(source, Service::new("trial", "1.0.0"))?;
//! let storage = builder.add::<Storage>(()).await?;
//! builder.add::<Delivery>(storage).await?;
//!
//! let mut instance = builder.build();
//! instance.start().await?;
//! // Модуль готов, когда сосед доступен.
//! tokio::time::timeout(std::time::Duration::from_secs(5), async {
//!     while instance.snapshot().readiness() != redup_bootstrap::Phase::Serving {
//!         tokio::task::yield_now().await;
//!     }
//! })
//! .await?;
//! instance.stop().await;
//! # Ok(())
//! # }
//! ```

#![deny(missing_docs)]

mod apoptosis;
mod bootstrap_config;
mod builder;
mod config_record;
mod context;
mod control_config;
mod dependency;
mod detection;
mod entry;
mod error;
mod grpc_config;
mod grpc_server;
mod guard;
mod halt;
mod http;
mod info_source;
mod init_policy;
mod instance;
mod link;
mod listener;
mod memory;
mod memory_config;
mod module;
mod no_settings;
mod oom_config;
mod panic_error;
mod probes;
mod rest_config;
mod routes;
mod runtime;
mod signals;
mod snapshot;
mod stopper;
mod telemetry;
mod watch_mode;
mod watchers_config;

pub use crate::apoptosis::Apoptosis;
pub use crate::bootstrap_config::BootstrapConfig;
pub use crate::builder::Builder;
pub use crate::context::Context;
pub use crate::control_config::ControlConfig;
pub use crate::dependency::{CustomProbe, DependencyBuilder, Init, grpc_probe};
pub use crate::error::{Error, ModuleError};
pub use crate::grpc_config::{ErrorConfig, GrpcConfig};
pub use crate::guard::{CallGuard, SurfaceGuard, SurfaceGuardError};
pub use crate::http::{Http, HttpError};
pub use crate::instance::{Instance, State};
pub use crate::link::Link;
pub use crate::memory_config::MemoryConfig;
pub use crate::module::Module;
pub use crate::no_settings::NoSettings;
pub use crate::oom_config::OomConfig;
pub use crate::rest_config::RestConfig;
pub use crate::snapshot::{ModuleSnapshot, Snapshot};
pub use crate::stopper::Stopper;
pub use crate::telemetry::{
    Average, BucketsByUnit, Capture, Counter, Gauge, Histogram, HistogramConfig, Labels, Level,
    Load, LoadKind, LoadWeights, LogMessage, Logging, LogsConfig, Meter, MetricError,
    MetricsConfig, Read, Service, Template, TracingConfig, Unit, Work,
};
pub use crate::watch_mode::WatchMode;
pub use crate::watchers_config::WatchersConfig;
pub use async_trait::async_trait;

pub use redup_abstractions::{
    Attempt, Dependency, DependencyRole, DependencyState, Health, Observation, Phase, Probe,
    ProbeSettings, Problem,
};
/// Клиенты gRPC: типы контрактов и фабрика нужны авторам модулей.
pub use redup_bootstrap_client as client;
/// Контракты и контракт ошибки gRPC: типы нужны авторам модулей.
pub use redup_bootstrap_grpc as grpc;
