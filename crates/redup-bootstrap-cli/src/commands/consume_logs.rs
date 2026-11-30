//! Команда `consume-logs`: поток журнала инстанса.

use std::time::Duration;

use futures_util::StreamExt as _;
use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::LogLevel;
use redup_cliar::{Command, Context, Error, Result};
use redup_primitives::Address;

use crate::commands::consume_keys::{self, KeyAction};
use crate::common::{DEFAULT_ADDRESS, Level, call_context, factory, parse_address};

/// Аргументы `consume-logs`.
#[derive(Debug, clap::Args, schemars::JsonSchema)]
pub(crate) struct ConsumeLogsArgs {
    /// Instance address.
    #[arg(default_value = DEFAULT_ADDRESS, value_parser = parse_address)]
    #[schemars(with = "String")]
    pub address: Address,
    /// Min log level.
    #[arg(long, value_enum, ignore_case = true, default_value = "info")]
    pub level: Level,
}

impl Command for ConsumeLogsArgs {
    async fn run(self, context: Context) -> Result<()> {
        let mut control = factory(Duration::from_secs(15), Duration::from_secs(15 * 60))
            .control(&self.address)
            .map_err(|error| Error::internal(error.to_string()))?;
        let call_context = call_context(&context);
        let mut level = self.level.proto() as i32;
        let keys = consume_keys::start();
        let (mut key_receiver, _key_guard) = match keys {
            Some((guard, receiver)) => (Some(receiver), Some(guard)),
            None => (None, None),
        };
        if key_receiver.is_some() {
            tracing::info!("Type '+' or '-' to increase or decrease a minimal log level.");
        } else {
            tracing::info!(
                "Input is not a terminal: minimal log level is fixed to {}.",
                level_name(level)
            );
        }

        loop {
            if context.is_cancelled() {
                return Ok(());
            }
            let mut stream = match control
                .consume_logs(
                    &call_context,
                    LogLevel::try_from(level).unwrap_or(LogLevel::Info),
                )
                .await
            {
                Ok(stream) => stream,
                Err(error) if error.code() == tonic::Code::Unimplemented => {
                    return Err(Error::internal(
                        "The instance does not support producing logs by this way; version 1.7 or newer is required.",
                    ));
                }
                Err(error) => {
                    tracing::error!(
                        "Failed in consuming. {:?}: {}. Going to reconnect...",
                        error.code(),
                        error.message()
                    );
                    tokio::select! {
                        () = tokio::time::sleep(Duration::from_secs(1)) => continue,
                        () = context.cancelled() => return Ok(()),
                    }
                }
            };

            let mut received = false;
            loop {
                let action = tokio::select! {
                    () = context.cancelled() => return Ok(()),
                    message = stream.next() => {
                        match message {
                            Some(Ok(message)) => {
                                received = true;
                                print(message);
                                continue;
                            }
                            None => {
                                if received {
                                    tracing::info!("Stream closed. Reconnecting...");
                                } else {
                                    tracing::warn!("Stream closed without messages. Reconnecting...");
                                }
                                break;
                            }
                            Some(Err(error)) => {
                                if error.code() == tonic::Code::Unimplemented {
                                    return Err(Error::internal(
                                        "The instance does not support producing logs by this way; version 1.7 or newer is required.",
                                    ));
                                }
                                if error.code() == tonic::Code::DeadlineExceeded {
                                    tracing::warn!("Reconnecting stream...");
                                } else {
                                    tracing::error!(
                                        "Failed in consuming. {:?}: {}. Going to reconnect...",
                                        error.code(),
                                        error.message()
                                    );
                                }
                                break;
                            }
                        }
                    }
                    action = async {
                        match key_receiver.as_mut() {
                            Some(receiver) => receiver.recv().await,
                            None => std::future::pending().await,
                        }
                    } => action,
                };
                match action {
                    Some(KeyAction::Cancel) => return Ok(()),
                    Some(KeyAction::Level(delta)) => {
                        let next = shift(level, delta);
                        if next != level {
                            tracing::info!(
                                "Changing minLogLevel: {} => {}",
                                level_name(level),
                                level_name(next)
                            );
                            level = next;
                            break;
                        }
                    }
                    None => return Ok(()),
                }
            }

            tokio::select! {
                () = tokio::time::sleep(Duration::from_secs(1)) => {}
                () = context.cancelled() => return Ok(()),
            }
        }
    }
}

/// Сдвинуть уровень в пределах `Trace..Fatal`.
fn shift(level: i32, delta: i32) -> i32 {
    (level + delta).clamp(LogLevel::Trace as i32, LogLevel::Fatal as i32)
}

/// Имя уровня для сообщений.
fn level_name(level: i32) -> &'static str {
    match LogLevel::try_from(level) {
        Ok(LogLevel::Trace) => "Trace",
        Ok(LogLevel::Debug) => "Debug",
        Ok(LogLevel::Info) => "Info",
        Ok(LogLevel::Warn) => "Warn",
        Ok(LogLevel::Error) => "Error",
        Ok(LogLevel::Fatal) => "Fatal",
        Ok(LogLevel::Unspecified) | Err(_) => "Unspecified",
    }
}

/// Напечатать сообщение журнала инстанса.
fn print(message: redup_bootstrap_grpc::contracts::redup::bootstrap::v1::LogMessage) {
    let text = match &message.exception {
        Some(exception) => format!(">>> {}\nEXCEPTION: {exception}", message.message),
        None => format!(">>> {}", message.message),
    };
    match LogLevel::try_from(message.level) {
        Ok(LogLevel::Trace) => tracing::trace!("{text}"),
        Ok(LogLevel::Debug) => tracing::debug!("{text}"),
        Ok(LogLevel::Info) => tracing::info!("{text}"),
        Ok(LogLevel::Warn) => tracing::warn!("{text}"),
        Ok(LogLevel::Error) => tracing::error!("{text}"),
        Ok(LogLevel::Fatal) => tracing::error!(fatal = true, "{text}"),
        Ok(LogLevel::Unspecified) | Err(_) => tracing::info!("{text}"),
    }
}
