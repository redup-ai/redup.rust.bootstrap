//! Команда `metrics`: метрики инстанса текстом Prometheus.

use std::time::Duration;

use redup_cliar::{Command, Context, Error, Result};
use redup_primitives::Address;

use crate::common::{DEFAULT_ADDRESS, call_context, factory, parse_address};

/// Аргументы `metrics`.
#[derive(Debug, clap::Args, schemars::JsonSchema)]
pub(crate) struct MetricsArgs {
    /// Instance address.
    #[arg(default_value = DEFAULT_ADDRESS, value_parser = parse_address)]
    #[schemars(with = "String")]
    pub address: Address,
}

impl Command for MetricsArgs {
    async fn run(self, context: Context) -> Result<()> {
        let mut metrics = factory(Duration::from_secs(15), Duration::from_secs(15 * 60))
            .metrics(&self.address)
            .map_err(|error| Error::internal(error.to_string()))?;
        let text = metrics
            .get_metrics(&call_context(&context))
            .await
            .map_err(|error| Error::internal(error.to_string()))?;
        tracing::info!("{text}");
        Ok(())
    }
}
