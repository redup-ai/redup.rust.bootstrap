//! Сборка приложения `bt`.

use redup_cliar::{App, ExitCode};
use redup_cliar_mcp::McpExt;

use crate::commands::bench::BenchArgs;
use crate::commands::change_logging::ChangeLoggingArgs;
use crate::commands::consume_logs::ConsumeLogsArgs;
use crate::commands::dump::DumpArgs;
use crate::commands::halt::HaltArgs;
use crate::commands::health::HealthArgs;
use crate::commands::info::InfoArgs;
use crate::commands::memory::MemoryArgs;
use crate::commands::metrics::MetricsArgs;
use crate::commands::ping::PingArgs;
use crate::commands::reflection::ReflectionArgs;
use crate::commands::request::RequestArgs;
use crate::commands::traffic::TrafficArgs;
use crate::commands::watch::WatchArgs;

/// Выполнить утилиту с аргументами процесса.
pub(crate) async fn run() -> ExitCode {
    let mut app = App::new(
        "bt",
        "Утилита для работы с bootstrap-службами",
        env!("CARGO_PKG_VERSION"),
    )
    .disable_log_level_hotkeys();
    app.command::<PingArgs>("ping", "Ping the instance via grpc.health.v1.Health")
        .command::<HealthArgs>("health", "Check health of service, module or instance")
        .command::<MetricsArgs>("metrics", "Get current metrics of instance")
        .command::<BenchArgs>(
            "bench",
            "Execute throughput benchmark of unicall (grpc or rest)",
        )
        .command::<InfoArgs>("info", "Get and print verbose info of instance")
        .command::<ReflectionArgs>("reflection", "Use reflection to extract proto-contracts")
        .command_hidden::<WatchArgs>("watch", "Watch health of service, module or instance")
        .command_hidden::<HaltArgs>("halt", "Halt the instance!")
        .command::<ChangeLoggingArgs>("change-logging", "Change global logging settings")
        .command_hidden::<ConsumeLogsArgs>("consume-logs", "Consume logs from the instance")
        .command::<MemoryArgs>("memory", "Memory diagnostics")
        .command::<DumpArgs>("dump", "Dump of requests")
        .command_hidden::<TrafficArgs>("traffic", "Network traffic producer and analyzer")
        .command::<RequestArgs>("request", "Network request-response analyzer");
    app.with_mcp().run().await
}
