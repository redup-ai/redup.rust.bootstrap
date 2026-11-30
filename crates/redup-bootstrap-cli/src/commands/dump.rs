//! Команда `dump`: поток запросов с записью тел в файлы.
use futures_util::StreamExt as _;

use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::DumpFilter;
use redup_cliar::{Command, Context, Error, Result};
use redup_primitives::{Address, HumanCount};

use crate::common::{DEFAULT_ADDRESS, call_context, factory, format, parse_address};

/// Аргументы `dump`.
#[derive(Debug, clap::Args, schemars::JsonSchema)]
pub(crate) struct DumpArgs {
    /// Instance address.
    #[arg(default_value = DEFAULT_ADDRESS, value_parser = parse_address)]
    #[schemars(with = "String")]
    pub address: Address,
    /// Method name of grpc-service to keep. May be null.
    #[arg(long)]
    pub method: Option<String>,
    /// Filter of exceptions source.
    #[arg(long, default_value = "internalException", value_parser = parse_status)]
    pub status: i32,
    /// Filter of exception name.
    #[arg(long)]
    pub exception: Option<String>,
    /// Keep requests body.
    #[arg(long, action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true", default_value = "true")]
    pub keep_requests: bool,
    /// Do not keep requests body.
    #[arg(long = "no-keep-requests")]
    pub no_keep_requests: bool,
    /// Keep responses body.
    #[arg(long, action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true", default_value = "true")]
    pub keep_responses: bool,
    /// Do not keep responses body.
    #[arg(long = "no-keep-responses")]
    pub no_keep_responses: bool,
    /// Limit of items to dump.
    #[arg(long, default_value_t = 1)]
    pub limit: i32,
    /// Path to dump.
    #[arg(long, default_value = "")]
    pub path: String,
}

/// Разобрать набор флагов исхода.
fn parse_status(text: &str) -> std::result::Result<i32, String> {
    let mut value = 0_i32;
    for token in text.split(',') {
        let key: String = token
            .trim()
            .chars()
            .filter(|ch| *ch != '-' && *ch != '_')
            .flat_map(char::to_lowercase)
            .collect();
        value |= match key.as_str() {
            "success" => 1,
            "internalexception" => 2,
            "externalexception" => 4,
            "allexceptions" => 6,
            "all" => 7,
            "undefined" => return Err("status filter cannot be undefined".to_owned()),
            _ => return Err(format!("unknown status filter '{token}'")),
        };
    }
    if value == 0 {
        return Err("status filter cannot be undefined".to_owned());
    }
    Ok(value)
}

impl Command for DumpArgs {
    async fn run(self, context: Context) -> Result<()> {
        let directory = if self.path.is_empty() {
            PathBuf::from(".")
        } else {
            PathBuf::from(&self.path)
        };
        std::fs::create_dir_all(&directory).map_err(|error| {
            Error::internal(format!("failed to create {}: {error}", directory.display()))
        })?;

        let mut control = factory(Duration::from_secs(15), Duration::from_secs(15 * 60))
            .control(&self.address)
            .map_err(|error| Error::internal(error.to_string()))?;
        let filter = DumpFilter {
            method: self.method,
            status_filter: self.status,
            exception_name: self.exception,
            keep_request: self.keep_requests && !self.no_keep_requests,
            keep_response: self.keep_responses && !self.no_keep_responses,
            limit: self.limit,
        };
        let mut stream = control
            .dump_requests(&call_context(&context), filter)
            .await
            .map_err(|error| Error::internal(error.to_string()))?;
        let mut processed = 0_u64;
        while let Some(item) = stream.next().await {
            let item = item.map_err(|error| Error::internal(error.to_string()))?;
            let name = file_name(&item.method);
            let mut info = String::new();
            let _ = writeln!(info, "{}, remote={}", item.method, item.remote_address);
            if let Some(request) = &item.request {
                let _ = writeln!(
                    info,
                    "Request of type {} and size {} bytes ({})",
                    request.r#type,
                    request.body.len(),
                    request.body.len().to_human_bi()
                );
                std::fs::write(
                    directory.join(format!("{name}-{}.bin", request.r#type)),
                    &request.body,
                )
                .map_err(|error| Error::internal(error.to_string()))?;
            }
            if let Some(response) = &item.response {
                let _ = writeln!(
                    info,
                    "Response of type {} and size {} bytes ({})",
                    response.r#type,
                    response.body.len(),
                    response.body.len().to_human_bi()
                );
                std::fs::write(
                    directory.join(format!("{name}-{}.bin", response.r#type)),
                    &response.body,
                )
                .map_err(|error| Error::internal(error.to_string()))?;
            }
            let _ = writeln!(
                info,
                "{} => {}, dt={}",
                format::timestamp(item.start_date.as_ref()),
                format::timestamp(item.end_date.as_ref()),
                elapsed(item.start_date.as_ref(), item.end_date.as_ref())
            );
            if let Some(exception) = &item.exception {
                let _ = writeln!(
                    info,
                    "Exception: {}, {}",
                    exception.r#type,
                    if exception.is_internal {
                        "inner"
                    } else {
                        "outer"
                    }
                );
                let _ = writeln!(info, "\t with message: {}", exception.message);
                if let Some(stack) = &exception.stack_trace {
                    let _ = writeln!(info, "\twith stack trace: {stack}");
                }
            }
            std::fs::write(directory.join(format!("{name}.info")), info)
                .map_err(|error| Error::internal(error.to_string()))?;
            let outcome = item
                .exception
                .as_ref()
                .map_or("success", |exception| exception.r#type.as_str());
            tracing::info!(
                "Dumped {processed}: {} from {}, {outcome}",
                item.method,
                item.remote_address
            );
            processed += 1;
        }
        tracing::info!("Fin.");
        Ok(())
    }
}

/// Имя файла по методу и текущему моменту.
fn file_name(method: &str) -> String {
    let ticks = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u128::from(elapsed.as_secs()) * 10_000_000 + u128::from(elapsed.subsec_nanos()) / 100
        });
    format!("{ticks:018}-{}", method.trim_matches('/').replace('/', "-"))
}

/// Длительность между двумя моментами protobuf.
fn elapsed(start: Option<&prost_types::Timestamp>, end: Option<&prost_types::Timestamp>) -> String {
    use redup_primitives::HumanDuration;

    let (Some(start), Some(end)) = (start, end) else {
        return String::new();
    };
    let seconds = end.seconds - start.seconds;
    let nanos = end.nanos - start.nanos;
    if seconds < 0 {
        return String::new();
    }
    let duration = if nanos < 0 {
        Duration::new(
            u64::try_from(seconds - 1).unwrap_or(0),
            (1_000_000_000 + nanos) as u32,
        )
    } else {
        Duration::new(u64::try_from(seconds).unwrap_or(0), nanos as u32)
    };
    duration.to_delta_time()
}
