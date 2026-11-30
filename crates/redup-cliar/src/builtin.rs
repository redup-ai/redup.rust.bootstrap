//! Встроенные команды каркаса.

use crate::command::Command;
use crate::context::Context;
use crate::error::Result;

/// Команда `version`: печатает имя и версию утилиты.
#[derive(Debug, clap::Args, schemars::JsonSchema)]
pub(crate) struct VersionArgs {}

impl Command for VersionArgs {
    async fn run(self, context: Context) -> Result<()> {
        context.line(format!(
            "{} {}",
            context.meta().name(),
            context.meta().version()
        ))
    }
}
