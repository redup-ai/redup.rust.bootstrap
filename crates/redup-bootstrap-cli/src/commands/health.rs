//! Команда `health`: разовая проверка состояния.

use std::time::Duration;

use redup_cliar::{Command, Context, Error, Result};
use redup_primitives::Address;

use crate::common::{DEFAULT_ADDRESS, call_context, factory, parse_address, serving_status};

/// Аргументы `health`.
#[derive(Debug, clap::Args, schemars::JsonSchema)]
pub(crate) struct HealthArgs {
    /// Instance address.
    #[arg(default_value = DEFAULT_ADDRESS, value_parser = parse_address)]
    #[schemars(with = "String")]
    pub address: Address,
    /// Timeout to get response.
    #[arg(long = "time-out", default_value = "10s", value_parser = parse_duration)]
    #[schemars(with = "String")]
    pub time_out: Duration,
    /// Grpc-service or module name.
    #[arg(long, default_value = "*")]
    pub service: String,
}

/// Разобрать длительность для `clap`.
fn parse_duration(text: &str) -> std::result::Result<Duration, String> {
    redup_primitives::parse_duration(text).map_err(|error| error.to_string())
}

impl Command for HealthArgs {
    async fn run(self, context: Context) -> Result<()> {
        let mut health = factory(self.time_out, Duration::from_secs(15 * 60))
            .health(&self.address)
            .map_err(|error| Error::internal(error.to_string()))?;
        let call_context = call_context(&context);
        let status = match health.check(&call_context, self.service).await {
            Ok(response) => serving_status(response.status),
            Err(error) if error.code() == tonic::Code::NotFound => "ServiceUnknown",
            Err(error) => return Err(Error::internal(error.to_string())),
        };
        tracing::info!("{status}");
        if status == "Serving" {
            context.line(status)?;
            Ok(())
        } else {
            Err(Error::user(status))
        }
    }
}
