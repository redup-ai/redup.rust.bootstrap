//! Команда `request`: проверка прохождения запроса.

use std::collections::BTreeMap;
use std::time::Duration;

use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::NetworkRequestRequest;
use redup_cliar::{Command, Context, Error, Result};
use redup_primitives::Address;
use time::OffsetDateTime;
use tonic::metadata::KeyAndValueRef;

use crate::common::{DEFAULT_ADDRESS, call_context_with_headers, factory, parse_address};

/// Аргументы `request`.
#[derive(Debug, clap::Args, schemars::JsonSchema)]
pub(crate) struct RequestArgs {
    /// Instance address.
    #[arg(default_value = DEFAULT_ADDRESS, value_parser = parse_address)]
    #[schemars(with = "String")]
    pub address: Address,
    /// Exception type. Example: OutOfMemoryException, DeadlineExceeded, System.Exception.
    #[arg(long = "ex")]
    pub exception: Option<String>,
    /// Echo message.
    #[arg(long)]
    pub echo: Option<String>,
    /// Delay.
    #[arg(long, value_parser = parse_duration)]
    #[schemars(with = "String")]
    pub delay: Option<Duration>,
    /// Time out for request.
    #[arg(long = "time-out", default_value = "15s", value_parser = parse_duration)]
    #[schemars(with = "String")]
    pub time_out: Duration,
    /// Route as chain nodes. Use ',' as a delimiter.
    #[arg(long, default_value = "")]
    pub route: String,
    /// Trails dictionary.
    #[arg(long, default_value = "", value_parser = parse_map)]
    #[schemars(with = "String")]
    pub trails: BTreeMap<String, String>,
    /// Headers dictionary.
    #[arg(long, default_value = "", value_parser = parse_map)]
    #[schemars(with = "String")]
    pub headers: BTreeMap<String, String>,
}

/// Разобрать длительность для `clap`.
fn parse_duration(text: &str) -> std::result::Result<Duration, String> {
    redup_primitives::parse_duration(text).map_err(|error| error.to_string())
}

/// Разобрать словарь строк для `clap`.
fn parse_map(text: &str) -> std::result::Result<BTreeMap<String, String>, String> {
    redup_cliar::value::parse_map(text)
}

impl Command for RequestArgs {
    async fn run(self, context: Context) -> Result<()> {
        let mut control = factory(self.time_out, Duration::from_secs(15 * 60))
            .control(&self.address)
            .map_err(|error| Error::internal(error.to_string()))?;
        let call_context = call_context_with_headers(&context, &self.headers)?;
        let request = NetworkRequestRequest {
            route: self
                .route
                .split(',')
                .filter(|node| !node.is_empty())
                .map(str::to_owned)
                .collect(),
            delay: self.delay.map(duration),
            exception_type: self.exception.clone(),
            echo_message: self.echo,
            trails: self.trails.into_iter().collect(),
        };
        let started = OffsetDateTime::now_utc();
        let response = control
            .network_request_diagnostics_parts(&call_context, request)
            .await;

        if let Some(expected) = &self.exception {
            return match response {
                Ok(_) => Err(Error::user("Exception not accured")),
                Err(error) => {
                    tracing::info!(
                        "RpcException without remapping:\n\tgRPC-Code: {:?} ({})\n\tmsg: '{}'",
                        error.code(),
                        error.code() as i32,
                        error.message()
                    );
                    let _ = expected;
                    Ok(())
                }
            };
        }

        let response = response.map_err(|error| Error::internal(error.to_string()))?;
        let request_headers = &response.response.request_headers;
        if request_headers.is_empty() {
            tracing::info!("No request headers");
        } else {
            let mut text = String::from("Request headers:");
            let mut headers: Vec<_> = request_headers.iter().collect();
            headers.sort_by(|left, right| left.0.cmp(right.0));
            for (name, value) in headers {
                text.push_str(&format!("\n\t{name}: {value}"));
            }
            tracing::info!("{text}");
        }

        let response_headers = metadata_lines(&response.headers);
        if response_headers.is_empty() {
            tracing::info!("No response headers");
        } else {
            tracing::info!("Response headers:\n\t{}", response_headers.join("\n\t"));
        }
        let response_trails = metadata_lines(&response.trailers);
        if response_trails.is_empty() {
            tracing::info!("No response trails");
        } else {
            tracing::info!("Response trails:\n\t{}", response_trails.join("\n\t"));
        }

        if let Some(deadline) = response.response.dead_line.as_ref() {
            let deadline = OffsetDateTime::from_unix_timestamp(deadline.seconds)
                .map(|moment| moment.replace_nanosecond(u32::try_from(deadline.nanos).unwrap_or(0)))
                .ok()
                .and_then(std::result::Result::ok);
            if let Some(deadline) = deadline {
                let real = (deadline - started).as_seconds_f64();
                let difference = real - self.time_out.as_secs_f64();
                if difference.abs() < 0.1 {
                    tracing::info!("Deadline: {deadline} (good)");
                } else {
                    let expected = OffsetDateTime::from_unix_timestamp_nanos(
                        started.unix_timestamp_nanos()
                            + i128::try_from(self.time_out.as_nanos()).unwrap_or(0),
                    )
                    .unwrap_or(started);
                    tracing::error!(
                        "Deadline: {deadline}, but should be {expected} ({difference:+.3}s)"
                    );
                }
            }
        }
        Ok(())
    }
}

/// Строки метаданных ответа: двоичные значения — шестнадцатеричной строкой.
fn metadata_lines(metadata: &tonic::metadata::MetadataMap) -> Vec<String> {
    metadata
        .iter()
        .map(|entry| match entry {
            KeyAndValueRef::Ascii(name, value) => {
                format!("{}: {}", name.as_str(), value.to_str().unwrap_or(""))
            }
            KeyAndValueRef::Binary(name, value) => {
                let bytes = value.to_bytes().unwrap_or_default();
                let mut text = String::with_capacity(bytes.len() * 2);
                for byte in bytes.iter() {
                    text.push_str(&format!("{byte:02x}"));
                }
                format!("{}: {text}", name.as_str())
            }
        })
        .collect()
}

/// Длительность protobuf из `std::time::Duration`.
fn duration(value: Duration) -> prost_types::Duration {
    prost_types::Duration {
        seconds: i64::try_from(value.as_secs()).unwrap_or(i64::MAX),
        nanos: i32::try_from(value.subsec_nanos()).unwrap_or(0),
    }
}
