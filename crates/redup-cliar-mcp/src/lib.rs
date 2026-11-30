//! Режим MCP: команды утилиты становятся инструментами для языковых моделей.
//!
//! Утилита получает режим одной строкой:
//!
//! ```ignore
//! use redup_cliar::App;
//! use redup_cliar_mcp::McpExt;
//!
//! let app = App::new("tool", "Описание", "1.0.0").with_mcp();
//! ```
//!
//! Сервер работает на стандартных потоках: стандартный вывод занят протоколом, журнал уходит
//! в поток ошибок. Каждый вызов проходит тот же разбор аргументов, что и в терминале; вывод
//! команды и сообщения журнала уровня `Info` и выше возвращаются текстом результата.

#![deny(missing_docs)]
#![forbid(unsafe_code)]

mod args;
mod catalog;
mod collect;
mod command;
mod executor;
mod handler;

pub use command::McpCommand;

use redup_cliar::App;

/// Добавление режима MCP к приложению.
pub trait McpExt {
    /// Добавить команду `mcp`.
    fn with_mcp(self) -> App;
}

impl McpExt for App {
    fn with_mcp(mut self) -> App {
        self.command_protocol::<McpCommand>(
            "mcp",
            "Serve registered commands as MCP tools over stdio (for LLM agents)",
        );
        self
    }
}
