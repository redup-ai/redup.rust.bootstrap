//! Помощник сборки контрактов gRPC: из proto-файлов получает сообщения, клиенты и серверы tonic,
//! таблицу методов, набор дескрипторов, аксессоры маркеров, манифесты инструментов MCP и
//! JSON-проекцию.
//!
//! Помощник вызывается из `build.rs` службы:
//!
//! ```ignore
//! fn main() {
//!     redup_stubgen::Config::new()
//!         .files(["proto/trial.proto"])
//!         .includes(["proto"])
//!         .grpc_crate("redup_bootstrap::grpc")
//!         .run()
//!         .expect("the contracts are generated");
//! }
//! ```
//!
//! В каталог сборки пишется один файл `contracts.rs` — модули пакетов и всё, что к ним относится.
//! Служба включает его целиком:
//!
//! ```ignore
//! pub mod contracts {
//!     #![allow(missing_docs, unreachable_pub, clippy::all)]
//!     include!(concat!(env!("OUT_DIR"), "/contracts.rs"));
//! }
//! ```
//!
//! Диагностики контракта — ошибка сборки: маркер не на своей сущности, маркер с опечаткой, два
//! маркера аутентификации на методе. Остальные замечания печатаются предупреждениями сборки.

#![deny(missing_docs)]
#![forbid(unsafe_code)]

mod codegen;
mod comments;
mod config;
mod descriptor;
mod diagnostics;
mod error;
mod generate;
mod markers;
mod names;
mod openapi;
mod routes;
mod scan;

pub use crate::config::Config;
pub use crate::diagnostics::{Diagnostic, Severity};
pub use crate::error::Error;
