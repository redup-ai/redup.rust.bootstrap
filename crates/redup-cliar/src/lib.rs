//! Каркас утилит командной строки: команды, аргументы, журнал и коды выхода.
//!
//! Утилита описывает команды структурами `clap`, а поведение — реализацией [`Command`].
//! Каркас добавляет к разбору аргументов общий журнал с колонками и сменой уровня на лету,
//! статус-футер, горячие клавиши, обработку сигналов и коды выхода. В неинтерактивном режиме
//! футер и горячие клавиши отключаются, а журнал продолжает работать.
//!
//! Одна и та же структура аргументов служит и разбору в терминале, и схеме инструмента MCP:
//! режим MCP (крейт `redup-cliar-mcp`) собирает из JSON-аргументов ту же командную строку и
//! проходит тот же разбор.

#![deny(missing_docs)]
#![forbid(unsafe_code)]

mod app;
mod app_meta;
mod builtin;
mod command;
mod command_entry;
mod command_info;
mod context;
mod error;
mod exit_code;
mod global_args;
mod hotkeys;
mod interrupt;
mod registry;
mod runner;

pub mod ansi;
pub mod buffer;
pub mod casing;
pub mod glyphs;
pub mod logging;
pub mod output;
pub mod progress;
pub mod spinner;
pub mod terminal;
pub mod value;

pub use app::App;
pub use app_meta::AppMeta;
pub use buffer::Buffer;
pub use command::Command;
pub use command_info::CommandInfo;
pub use context::Context;
pub use error::{Error, Result};
pub use exit_code::ExitCode;
pub use output::Output;
pub use terminal::{Capabilities, StatusFooter, Terminal};
pub use value::CliValue;
