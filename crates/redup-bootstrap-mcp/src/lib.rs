//! Публикация методов gRPC как инструментов MCP.
//!
//! Инструменты объявляются в proto маркером `[mcp]`; кодогенерация пишет манифест
//! [`redup_stubgen_runtime::Tool`]. Служба привязывает манифесты контракта к группе во время сборки:
//!
//! ```
//! use redup_bootstrap_mcp::McpCatalog;
//!
//! static TOOLS: &[redup_stubgen_runtime::Tool] = &[];
//! static FORMATS: &[redup_stubgen_runtime::FieldFormat] = &[];
//!
//! let catalog = McpCatalog::new();
//! catalog.bind("trial", TOOLS, FORMATS);
//! ```
//!
//! Шлюз — необязательный модуль: секция `mcp` включает слушатель на своём порту.
//! Транспорт — streamable HTTP без состояния, пути `/mcp` и `/mcp/{группа}`. Вызов идёт в тот же
//! gRPC-роутер в процессе: действуют предел, метрики, корреляция, крайние сроки и контракт ошибки.
//! Граница ошибок безопасная: прикладная ошибка приходит результатом инструмента с `isError`,
//! внутренняя — текстом с идентификатором корреляции.
//!
//! Защиту поверхности ставит ядро: модуль аутентификации регистрирует [`SurfaceGuard`] под именем
//! `mcp`, шлюз забирает его и оборачивает роутер. Поэтому модуль Auth добавляется раньше шлюза.
//!
//! [`SurfaceGuard`]: redup_bootstrap::SurfaceGuard

#![deny(missing_docs)]
#![forbid(unsafe_code)]

mod arguments;
mod call;
mod catalog;
mod config;
mod conversion;
mod error;
mod formats;
mod gateway;
mod metrics;
mod module;
mod router;
mod schema;
mod server;
#[cfg(test)]
mod test_contract;

pub use catalog::McpCatalog;
pub use config::McpConfig;
pub use error::McpError;
pub use module::McpModule;
