//! Команда `memory`: диагностика памяти процесса.

use std::time::Duration;

use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::MemoryDiagnosticsRequest;
use redup_cliar::{Command, Context, Error, Result};
use redup_primitives::{Address, HumanCount};

use crate::common::{DEFAULT_ADDRESS, call_context, factory, format, parse_address};

/// Аргументы `memory`.
#[derive(Debug, clap::Args, schemars::JsonSchema)]
pub(crate) struct MemoryArgs {
    /// Instance address.
    #[arg(default_value = DEFAULT_ADDRESS, value_parser = parse_address)]
    #[schemars(with = "String")]
    pub address: Address,
    /// Force collect memory garbage before gather metrics.
    #[arg(long)]
    pub collect: bool,
}

impl Command for MemoryArgs {
    async fn run(self, context: Context) -> Result<()> {
        let mut control = factory(Duration::from_secs(15), Duration::from_secs(15 * 60))
            .control(&self.address)
            .map_err(|error| Error::internal(error.to_string()))?;
        let info = control
            .memory_diagnostics(
                &call_context(&context),
                MemoryDiagnosticsRequest {
                    collect: self.collect,
                },
            )
            .await
            .map_err(|error| Error::internal(error.to_string()))?;

        let mut text = String::new();
        if let Some(collection) = &info.current_collection {
            let elapsed = collection.elapsed.as_ref().map_or(Duration::ZERO, |value| {
                let seconds = u64::try_from(value.seconds).unwrap_or(0);
                let nanos = u32::try_from(value.nanos).unwrap_or(0);
                Duration::new(seconds, nanos)
            });
            text.push_str(&format!(
                "Collection result: Collected {}, Elapsed {}\n",
                collection.collected.to_human_bi(),
                format::human_duration(collection.elapsed.as_ref())
            ));
            let _ = elapsed;
        }
        text.push_str(&format!(
            "\tWorkingSet: {}\n",
            info.working_set.to_human_bi()
        ));
        text.push_str(&format!(
            "\tGC Stats: Used {}, PinnedObjectsCount: {}, FinalizationPendingCount: {}, PauseTimeRatio: {:.5}\n",
            info.gc_memory.to_human_bi(),
            info.pinned_objects_count,
            info.finalization_pending_count,
            info.pause_time_ratio
        ));
        let generations: Vec<String> = info
            .small_object_heap_generations
            .iter()
            .take(3)
            .map(|value| value.to_human_bi())
            .collect();
        text.push_str(&format!("\t\tSOH: {}\n", generations.join("  ")));
        text.push_str(&format!(
            "\t\tLOH: {}\n",
            info.large_object_heap.to_human_bi()
        ));
        text.push_str(&format!(
            "\t\tPOH: {}",
            info.pinned_object_heap.to_human_bi()
        ));
        tracing::info!("{text}");
        Ok(())
    }
}
