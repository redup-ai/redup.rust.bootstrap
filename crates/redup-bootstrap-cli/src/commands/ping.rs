//! Команда `ping`: опрос `Health.Check` со статистикой.

use std::time::{Duration, Instant};

use prost::Message as _;
use redup_bootstrap_grpc::contracts::grpc::health::v1::HealthCheckRequest;
use redup_cliar::{Command, Context, Error, Result};
use redup_primitives::Address;

use crate::common::{DEFAULT_ADDRESS, call_context, factory, parse_address, serving_status};

/// Аргументы `ping`.
#[derive(Debug, clap::Args, schemars::JsonSchema)]
pub(crate) struct PingArgs {
    /// Instance address.
    #[arg(default_value = DEFAULT_ADDRESS, value_parser = parse_address)]
    #[schemars(with = "String")]
    pub address: Address,
    /// Delay to retry.
    #[arg(long, default_value = "1s", value_parser = parse_duration)]
    #[schemars(with = "String")]
    pub delay: Duration,
    /// Timeout to get response.
    #[arg(long = "time-out", default_value = "1s", value_parser = parse_duration)]
    #[schemars(with = "String")]
    pub time_out: Duration,
    /// Name of grpc service to ping.
    #[arg(long, default_value = "grpc.health.v1.Health")]
    pub service: String,
    /// Print trails to console.
    #[arg(long)]
    pub verbose: bool,
    /// Count of requests to send; 0 - infinite.
    #[arg(long, default_value_t = 4)]
    pub count: i64,
}

/// Разобрать длительность для `clap`.
fn parse_duration(text: &str) -> std::result::Result<Duration, String> {
    redup_primitives::parse_duration(text).map_err(|error| error.to_string())
}

impl Command for PingArgs {
    async fn run(self, context: Context) -> Result<()> {
        let mut health = factory(self.time_out, Duration::from_secs(15 * 60))
            .health(&self.address)
            .map_err(|error| Error::internal(error.to_string()))?;
        let call_context = call_context(&context);
        let request_size = HealthCheckRequest {
            service: self.service.clone(),
        }
        .encoded_len();

        let mut sent = 0_i64;
        let mut success = 0_u64;
        let mut failed = 0_u64;
        let mut minimum = u128::MAX;
        let mut maximum = 0_u128;
        let mut total = 0_u128;
        let infinite = self.count == 0;

        loop {
            if context.is_cancelled() {
                break;
            }
            if !infinite && sent >= self.count {
                break;
            }
            sent += 1;
            let started = Instant::now();
            let response = health
                .check_response(&call_context, self.service.clone())
                .await;
            let elapsed = started.elapsed().as_millis();
            match response {
                Ok(response) => {
                    success += 1;
                    minimum = minimum.min(elapsed);
                    maximum = maximum.max(elapsed);
                    total += elapsed;
                    let status = serving_status(response.get_ref().status);
                    let details = if self.verbose {
                        response
                            .metadata()
                            .get("redup-bootstrap-instance-id")
                            .and_then(|value| value.to_str().ok())
                            .map_or_else(
                                || " (old bootstrap, pre v1.5)".to_owned(),
                                |value| format!(" {}", value.chars().take(8).collect::<String>()),
                            )
                    } else {
                        String::new()
                    };
                    tracing::info!(
                        "Reply from {}: bytes={request_size} time={elapsed}ms status={status}{details}",
                        self.address
                    );
                }
                Err(error) => {
                    failed += 1;
                    tracing::error!("ex={:?} msg={}", error.code(), error.message());
                }
            }
            if context.is_cancelled() || (!infinite && sent >= self.count) {
                break;
            }
            let pause = self.delay.saturating_sub(started.elapsed());
            tokio::select! {
                () = tokio::time::sleep(pause) => {}
                () = context.cancelled() => break,
            }
        }

        if let Some(loss) = (failed * 100).checked_div(success + failed) {
            context.line(format!(
                "Ping statistics:\n\tPackets: Send = {sent}, Received = {success}, Lost = {failed} ({loss}% loss)"
            ))?;
        }
        if success > 0 {
            let divisor = u128::from(success);
            context.line(format!(
                "Approximate round trip times in milli-seconds:\n\tMinimum = {minimum}ms, Average = {}ms, Maximum = {maximum}ms",
                total / divisor
            ))?;
        }
        if success == 0 && failed > 0 {
            return Err(Error::user(format!(
                "All {failed} ping(s) to {} failed",
                self.address
            )));
        }
        Ok(())
    }
}
