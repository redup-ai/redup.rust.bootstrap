//! Двигатель зависимостей: регистрация зависимости модуля от соседа, зонд, инициализация,
//! фоновый цикл состояний и режимы наблюдения.
//!
//! Модуль создаёт зависимости с настройками `WatchSettings` и регистрирует их построителем
//! `DependencyBuilder`: зонд — тип с реализацией `Probe`, необязательную инициализацию `Init` и
//! необязательное переопределение режима наблюдения. Дескриптор `Dependency` публикует состояние
//! соседа, и на него полагается здоровье модуля.

mod builder;
mod custom_probe;
mod dependencies;
mod grpc_probe;
mod init;
mod runner;
mod spec;
#[cfg(test)]
mod tests;
mod watch_settings;

pub use builder::DependencyBuilder;
pub use custom_probe::CustomProbe;
pub(crate) use dependencies::{Dependencies, DependencyHandle};
pub use grpc_probe::grpc_probe;
pub use init::Init;
pub(crate) use watch_settings::WatchSettings;
