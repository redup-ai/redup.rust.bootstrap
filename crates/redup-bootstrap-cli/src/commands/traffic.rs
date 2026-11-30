//! Команда `traffic`: генератор и анализатор сетевого трафика.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use redup_bootstrap_grpc::CompressionMode;
use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::NetworkTrafficRequest;
use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::network_traffic_request::PayloadProperties;
use redup_cliar::{Command, Context, Error, Result};
use redup_primitives::{Address, HumanCount};

use crate::common::{DEFAULT_ADDRESS, call_context, factory_with_compression, parse_address};

/// Аргументы `traffic`.
#[derive(Debug, clap::Args, schemars::JsonSchema)]
pub(crate) struct TrafficArgs {
    /// Instance address.
    #[arg(default_value = DEFAULT_ADDRESS, value_parser = parse_address)]
    #[schemars(with = "String")]
    pub address: Address,
    /// Generate compressible traffic.
    #[arg(long)]
    pub compressible: bool,
    /// Size of a single payload pack.
    #[arg(long, default_value = "1Mi", value_parser = parse_size)]
    pub size: u32,
    /// Threads count of requests.
    #[arg(long, default_value_t = 4)]
    pub threads: i32,
    /// Traffic mode.
    #[arg(long, value_enum, ignore_case = true, default_value = "biDirection")]
    pub mode: Direction,
    /// Compress requests by client.
    #[arg(long, action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true", default_value = "true")]
    pub compress_requests: bool,
    /// Do not compress requests by client.
    #[arg(long = "no-compress-requests")]
    pub no_compress_requests: bool,
}

/// Направление трафика.
#[allow(clippy::enum_variant_names)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum, schemars::JsonSchema)]
#[value(rename_all = "camelCase")]
#[schemars(rename_all = "camelCase")]
pub(crate) enum Direction {
    /// Только к службе.
    ToServer,
    /// Только от службы.
    ToClient,
    /// В обе стороны.
    BiDirection,
}

/// Разобрать размер для `clap`.
fn parse_size(text: &str) -> std::result::Result<u32, String> {
    redup_primitives::parse_size(text).map_err(|error| error.to_string())
}

impl Command for TrafficArgs {
    async fn run(self, context: Context) -> Result<()> {
        if self.threads < 0 {
            return Err(Error::user("threads count cannot be negative"));
        }
        let per_request = match self.mode {
            Direction::BiDirection => u64::from(self.size).saturating_mul(2),
            Direction::ToServer | Direction::ToClient => u64::from(self.size),
        };
        let compression = if self.compress_requests && !self.no_compress_requests {
            CompressionMode::ClientRequestsAndServerResponses
        } else {
            CompressionMode::ServerResponses
        };
        let factory = factory_with_compression(
            Duration::from_secs(15),
            Duration::from_secs(15 * 60),
            compression,
        );
        let total = Arc::new(AtomicU64::new(0));
        let interval = Arc::new(AtomicU64::new(0));

        for _ in 0..self.threads {
            let mut control = factory
                .control(&self.address)
                .map_err(|error| Error::internal(error.to_string()))?;
            let context = context.clone();
            let total = Arc::clone(&total);
            let interval = Arc::clone(&interval);
            let payload = payload(self.size, self.compressible);
            let mode = self.mode;
            let compressible = self.compressible;
            let size = self.size;
            tokio::spawn(async move {
                let call_context = call_context(&context);
                loop {
                    if context.is_cancelled() {
                        return;
                    }
                    let request = request(mode, &payload, size, compressible);
                    match control
                        .network_traffic_diagnostics(&call_context, request)
                        .await
                    {
                        Ok(_) => {
                            total.fetch_add(1, Ordering::Relaxed);
                            interval.fetch_add(1, Ordering::Relaxed);
                        }
                        Err(error) if error.code() == tonic::Code::Unavailable => {
                            eprint!("s");
                            tokio::select! {
                                () = tokio::time::sleep(Duration::from_secs(1)) => {}
                                () = context.cancelled() => return,
                            }
                        }
                        Err(error) => {
                            tracing::error!(
                                "REX: {:?} | {} | cancellation={}",
                                error.code(),
                                error.message(),
                                context.is_cancelled()
                            );
                            tokio::select! {
                                () = tokio::time::sleep(Duration::from_secs(1)) => {}
                                () = context.cancelled() => return,
                            }
                        }
                    }
                }
            });
        }

        let mut previous = Instant::now();
        loop {
            tokio::select! {
                () = tokio::time::sleep(Duration::from_secs(10)) => {}
                () = context.cancelled() => break,
            }
            let elapsed = previous.elapsed();
            previous = Instant::now();
            let total_requests = total.load(Ordering::Relaxed);
            let pack_requests = interval.swap(0, Ordering::Relaxed);
            let total_bytes = total_requests.saturating_mul(per_request);
            let pack_bytes = pack_requests.saturating_mul(per_request);
            tracing::info!(
                "Total: reqs={total_requests}, speed={}\tPack: reqs={pack_requests}, speed={}",
                total_bytes.to_speed_bi(elapsed),
                pack_bytes.to_speed_bi(elapsed)
            );
        }
        tracing::info!("Finished by user token");
        Ok(())
    }
}

/// Запрос проверки трафика для выбранного направления.
fn request(
    mode: Direction,
    payload: &[u8],
    size: u32,
    compressible: bool,
) -> NetworkTrafficRequest {
    match mode {
        Direction::ToServer => NetworkTrafficRequest {
            incoming_payload: payload.to_vec(),
            outgoing_payload: Some(PayloadProperties {
                size: 0,
                compressible: false,
            }),
        },
        Direction::ToClient => NetworkTrafficRequest {
            incoming_payload: Vec::new(),
            outgoing_payload: Some(PayloadProperties { size, compressible }),
        },
        Direction::BiDirection => NetworkTrafficRequest {
            incoming_payload: payload.to_vec(),
            outgoing_payload: Some(PayloadProperties { size, compressible }),
        },
    }
}

/// Пакет заданного размера: сжимаемый или псевдослучайный с постоянным зерном.
fn payload(size: u32, compressible: bool) -> Vec<u8> {
    if compressible {
        return vec![42; size as usize];
    }
    let mut state = 1_u32;
    let mut data = Vec::with_capacity(size as usize);
    for _ in 0..size {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        data.push((state & 0xff) as u8);
    }
    data
}
