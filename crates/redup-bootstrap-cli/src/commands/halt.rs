//! Команда `halt`: остановка инстанса.

use std::time::Duration;

use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::HaltCommand;
use redup_cliar::{Command, Context, Error, Result};
use redup_primitives::Address;

use crate::common::{DEFAULT_ADDRESS, call_context, factory, parse_address};

/// Аргументы `halt`.
#[derive(Debug, clap::Args, schemars::JsonSchema)]
pub(crate) struct HaltArgs {
    /// Instance address.
    #[arg(default_value = DEFAULT_ADDRESS, value_parser = parse_address)]
    #[schemars(with = "String")]
    pub address: Address,
    /// Delay before halt.
    #[arg(long, value_parser = parse_duration)]
    #[schemars(with = "String")]
    pub delay: Option<Duration>,
    /// Message to log.
    #[arg(long)]
    pub message: Option<String>,
    /// Fail fast process.
    #[arg(long)]
    pub fast: bool,
    /// Inflate memory without limit.
    #[arg(long)]
    pub inflate: bool,
}

/// Разобрать длительность для `clap`.
fn parse_duration(text: &str) -> std::result::Result<Duration, String> {
    redup_primitives::parse_duration(text).map_err(|error| error.to_string())
}

impl Command for HaltArgs {
    async fn run(self, context: Context) -> Result<()> {
        let mut control = factory(Duration::from_secs(15), Duration::from_secs(15 * 60))
            .control(&self.address)
            .map_err(|error| Error::internal(error.to_string()))?;
        let command = HaltCommand {
            delay: self.delay.map(|delay| prost_types::Duration {
                seconds: i64::try_from(delay.as_secs()).unwrap_or(i64::MAX),
                nanos: i32::try_from(delay.subsec_nanos()).unwrap_or(0),
            }),
            message: self.message,
            fail_fast: self.fast,
            inflate_memory: self.inflate,
        };
        control
            .halt(&call_context(&context), command)
            .await
            .map_err(|error| Error::internal(error.to_string()))?;
        tracing::info!("Command sent");
        Ok(())
    }
}
