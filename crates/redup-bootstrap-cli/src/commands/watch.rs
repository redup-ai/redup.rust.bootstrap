//! Команда `watch`: бесконечное наблюдение за состоянием.
use futures_util::StreamExt as _;

use std::time::Duration;

use redup_bootstrap_grpc::contracts::grpc::health::v1::health_check_response::ServingStatus;
use redup_cliar::{Command, Context, Error, Result};
use redup_primitives::Address;

use crate::common::{DEFAULT_ADDRESS, call_context, factory, parse_address};

/// Аргументы `watch`.
#[derive(Debug, clap::Args, schemars::JsonSchema)]
pub(crate) struct WatchArgs {
    /// Instance address.
    #[arg(default_value = DEFAULT_ADDRESS, value_parser = parse_address)]
    #[schemars(with = "String")]
    pub address: Address,
    /// Timeout to get response.
    #[arg(long, default_value = "10s", value_parser = parse_duration)]
    #[schemars(with = "String")]
    pub timeout: Duration,
    /// Prefer gRPC stream (Watch-method) over unicall (Check-method).
    #[arg(long, action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true", default_value = "true")]
    pub stream: bool,
    /// Prefer unicall (Check-method) over gRPC stream (Watch-method).
    #[arg(long = "no-stream")]
    pub no_stream: bool,
    /// Grpc-service or module name.
    #[arg(long, default_value = "")]
    pub service: String,
}

/// Разобрать длительность для `clap`.
fn parse_duration(text: &str) -> std::result::Result<Duration, String> {
    redup_primitives::parse_duration(text).map_err(|error| error.to_string())
}

impl Command for WatchArgs {
    async fn run(self, context: Context) -> Result<()> {
        let name = format!("{}/{}", self.address, self.service);
        let mut health = factory(Duration::from_secs(15), Duration::from_secs(7))
            .health(&self.address)
            .map_err(|error| Error::internal(error.to_string()))?;
        let call_context = call_context(&context);
        let mut use_stream = self.stream && !self.no_stream;
        let mut previous: Option<bool> = None;
        while !context.is_cancelled() {
            if use_stream {
                match health.watch(&call_context, self.service.clone()).await {
                    Ok(mut stream) => loop {
                        let message = tokio::select! {
                            () = context.cancelled() => return Ok(()),
                            message = stream.next() => message,
                        };
                        match message {
                            Some(Ok(response)) => {
                                let healthy = ServingStatus::try_from(response.status)
                                    == Ok(ServingStatus::Serving);
                                report(&name, healthy, &mut previous);
                            }
                            None => {
                                tracing::info!(
                                    "Watcher[{name}]: Streaming method 'Watch' needs to reconnect. Stream closed."
                                );
                                break;
                            }
                            Some(Err(error)) => {
                                codereport(error.code(), &name, &mut use_stream);
                                break;
                            }
                        }
                    },
                    Err(error) => {
                        if matches!(
                            error.code(),
                            tonic::Code::Unimplemented | tonic::Code::ResourceExhausted
                        ) {
                            tracing::info!(
                                "Watcher[{name}]: Streaming method 'Watch' is not implemented. Fallback to unicall method 'Check'."
                            );
                            use_stream = false;
                        } else {
                            tracing::warn!("Watcher[{name}]: {error}");
                        }
                    }
                }
            } else {
                let status = health.check(&call_context, self.service.clone()).await;
                let healthy = status.is_ok_and(|response| {
                    ServingStatus::try_from(response.status) == Ok(ServingStatus::Serving)
                });
                report(&name, healthy, &mut previous);
                tokio::select! {
                    () = tokio::time::sleep(self.timeout) => {}
                    () = context.cancelled() => return Ok(()),
                }
            }
        }
        Ok(())
    }
}

/// Сообщение о смене состояния.
fn report(name: &str, healthy: bool, previous: &mut Option<bool>) {
    if *previous == Some(healthy) {
        return;
    }
    if let Some(was) = previous {
        tracing::debug!(
            "Watcher[{name}]: Status has changed, {} => {}.",
            if *was { "Serving" } else { "NotServing" },
            if healthy { "Serving" } else { "NotServing" }
        );
    }
    if healthy {
        tracing::info!("Watcher[{name}]: Is healthy.");
    } else {
        tracing::warn!("Watcher[{name}]: Is not healthy.");
    }
    *previous = Some(healthy);
}

/// Разобрать ошибку потока: часть ошибок переводит наблюдение на `Check`.
fn codereport(code: tonic::Code, name: &str, use_stream: &mut bool) {
    match code {
        tonic::Code::Unimplemented | tonic::Code::ResourceExhausted => {
            tracing::info!(
                "Watcher[{name}]: Streaming method 'Watch' is not implemented. Fallback to unicall method 'Check'."
            );
            *use_stream = false;
        }
        tonic::Code::DeadlineExceeded => {
            tracing::info!(
                "Watcher[{name}]: Streaming method 'Watch' needs to reconnect. Deadline reached."
            );
        }
        _ => {
            tracing::warn!("Watcher[{name}]: {code:?}");
        }
    }
}
