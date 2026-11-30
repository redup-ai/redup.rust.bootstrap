//! Команда `change-logging`: смена настроек журнала инстанса.

use std::time::Duration;

use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::ChangeGlobalLoggingCommand;
use redup_cliar::{Command, Context, Error, Result};
use redup_primitives::Address;

use crate::common::{DEFAULT_ADDRESS, Level, call_context, factory, parse_address};

/// Аргументы `change-logging`.
#[derive(Debug, clap::Args, schemars::JsonSchema)]
pub(crate) struct ChangeLoggingArgs {
    /// Instance address.
    #[arg(default_value = DEFAULT_ADDRESS, value_parser = parse_address)]
    #[schemars(with = "String")]
    pub address: Address,
    /// Global min log level.
    #[arg(long, value_enum, ignore_case = true, default_value = "unspecified")]
    pub level: Level,
    /// Template of log-file.
    #[arg(long)]
    pub template: Option<String>,
}

impl Command for ChangeLoggingArgs {
    async fn run(self, context: Context) -> Result<()> {
        let mut control = factory(Duration::from_secs(15), Duration::from_secs(15 * 60))
            .control(&self.address)
            .map_err(|error| Error::internal(error.to_string()))?;
        let command = ChangeGlobalLoggingCommand {
            level: self.level.proto() as i32,
            template: self.template,
        };
        control
            .change_global_logging(&call_context(&context), command)
            .await
            .map_err(|error| Error::internal(error.to_string()))?;
        tracing::info!("Command sent");
        Ok(())
    }
}
