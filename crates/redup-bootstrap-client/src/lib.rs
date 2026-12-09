//! Фабрика клиентов gRPC и клиенты инфраструктурных контрактов.
//!
//! Клиент создаётся только фабрикой: она даёт всем каналам настройки `grpc.client`, продолжает
//! цепочку заголовков и трассировки, учитывает исходящую нагрузку и записывает неудачи с
//! ограничением частоты.

mod clients;
mod config;
mod connector;
mod error;
mod factory;
mod generated_client;
mod load;
mod log;
mod network;
mod stream;

#[cfg(test)]
mod tls_tests;

pub use clients::{ControlClient, HealthClient, InfoClient, MetricsClient};
pub use config::{ClientConfig, KeepAliveConfig, KeepAlivePolicy};
pub use error::{ClientError, code_name};
pub use factory::{ClientFactory, Settings};
pub use generated_client::GeneratedClient;
pub use load::{CallLoad, LoadGuard, NoLoad};
pub use network::NetworkDiagnostics;
pub use stream::GuardedStream;
