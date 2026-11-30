//! Вызов команды по разобранным аргументам.

use std::future::Future;
use std::pin::Pin;

use crate::context::Context;
use crate::error::Result;

/// Будущее выполнения команды.
pub(crate) type CommandFuture = Pin<Box<dyn Future<Output = Result<()>> + Send>>;

/// Функция выполнения команды: связывает `clap`-аргументы с реализацией.
pub(crate) type Runner = fn(clap::ArgMatches, Context) -> CommandFuture;
