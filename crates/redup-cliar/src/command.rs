//! Команда утилиты: разбор аргументов и выполнение.

use std::future::Future;

use crate::context::Context;
use crate::error::Result;

/// Команда утилиты.
///
/// Структура аргументов одновременно служит разбору в терминале и схеме инструмента MCP.
/// Выполнение получает [`Context`] с отменой, выводом, журналом и терминалом.
pub trait Command:
    clap::Args + clap::FromArgMatches + schemars::JsonSchema + Send + Sized + 'static
{
    /// Выполнить команду.
    fn run(self, context: Context) -> impl Future<Output = Result<()>> + Send;
}
