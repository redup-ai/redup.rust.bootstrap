//! Команда `bench`: замер пропускной способности gRPC и REST.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use redup_cliar::{Command, Context, Error, Result};
use redup_primitives::Address;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::common::{DEFAULT_ADDRESS, call_context, factory, parse_address};

/// Аргументы `bench`.
#[derive(Debug, clap::Args, schemars::JsonSchema)]
pub(crate) struct BenchArgs {
    /// Instance address.
    #[arg(default_value = DEFAULT_ADDRESS, value_parser = parse_address)]
    #[schemars(with = "String")]
    pub address: Address,
    /// Set of benchmarks: grpc, rest or both.
    #[arg(long, default_value = "grpc")]
    pub set: String,
    /// Limit of concurrency.
    #[arg(long, default_value_t = 128)]
    pub concurrency: i32,
    /// Print short stat.
    #[arg(long)]
    pub print: bool,
}

/// Наборы замера.
#[derive(Debug, Clone, Copy, Default)]
struct BenchSet {
    grpc: bool,
    rest: bool,
}

/// Разобрать наборы замера.
fn parse_set(text: &str) -> Result<BenchSet> {
    let mut set = BenchSet::default();
    for token in text.split(',') {
        match token.trim().to_ascii_lowercase().as_str() {
            "grpc" => set.grpc = true,
            "rest" => set.rest = true,
            "none" | "" => {}
            other => return Err(Error::user(format!("unknown benchmark set '{other}'"))),
        }
    }
    Ok(set)
}

impl Command for BenchArgs {
    async fn run(self, context: Context) -> Result<()> {
        if self.concurrency < 0 {
            return Err(Error::user("concurrency cannot be negative"));
        }
        let set = parse_set(&self.set)?;
        if !set.grpc && !set.rest {
            return Ok(());
        }
        let factory = factory(Duration::from_secs(15), Duration::from_secs(15 * 60));
        let client_version = version_without_patch();
        let server_version = instance_version(&factory, &self.address, &context).await;

        if set.grpc {
            self.grpc(&context, &factory, &server_version, &client_version)
                .await?;
        }
        if set.rest {
            self.rest(&context, &factory, &server_version).await?;
        }
        Ok(())
    }
}

impl BenchArgs {
    /// Замер gRPC.
    async fn grpc(
        &self,
        context: &Context,
        factory: &redup_bootstrap_client::ClientFactory,
        server_version: &str,
        client_version: &str,
    ) -> Result<()> {
        let mut health = factory
            .health(&self.address)
            .map_err(|error| Error::internal(error.to_string()))?;
        let call_context = call_context(context);
        let mut status = health
            .check(&call_context, "*")
            .await
            .map(|response| crate::common::serving_status(response.status))
            .unwrap_or("Unknown");
        if status != "Serving" {
            tracing::info!("Status: {status}.");
            tokio::time::sleep(Duration::from_millis(100)).await;
            status = health
                .check(&call_context, "*")
                .await
                .map(|response| crate::common::serving_status(response.status))
                .unwrap_or("Unknown");
            tracing::info!("Retry status: {status}.");
        } else {
            tracing::info!("Status: {status}.");
        }
        tracing::info!("Server version = {server_version}, Client version = {client_version}");
        tracing::info!("Startng grpc benchmark...");
        let mut scores = Vec::new();
        let mut threads = 1_i32;
        while threads <= self.concurrency {
            let score = self.grpc_step(factory, context, threads).await;
            tracing::info!("{threads}-thread rate: {score:.2}rps");
            scores.push(score);
            threads = threads.saturating_mul(2);
        }
        if self.print {
            let rates: Vec<String> = scores.iter().map(|score| format!("{score:.0}")).collect();
            tracing::info!(
                "| {} | {} | {client_version} | {server_version} | {} |",
                today(),
                machine(),
                rates.join(" | ")
            );
        }
        Ok(())
    }

    /// Одна ступень gRPC: `threads` потоков в течение пяти секунд.
    async fn grpc_step(
        &self,
        factory: &redup_bootstrap_client::ClientFactory,
        context: &Context,
        threads: i32,
    ) -> f64 {
        let total = Arc::new(AtomicU64::new(0));
        let started = Instant::now();
        let deadline = Duration::from_secs(5);
        let mut tasks = Vec::new();
        for _ in 0..threads {
            let mut health = match factory.health(&self.address) {
                Ok(client) => client,
                Err(_) => continue,
            };
            let call_context = call_context(context);
            let total = Arc::clone(&total);
            let context = context.clone();
            tasks.push(tokio::spawn(async move {
                while started.elapsed() < deadline && !context.is_cancelled() {
                    if health.check(&call_context, "").await.is_ok() {
                        total.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }));
        }
        for task in tasks {
            let _ = task.await;
        }
        total.load(Ordering::Relaxed) as f64 / started.elapsed().as_secs_f64().max(f64::EPSILON)
    }

    /// Замер REST.
    async fn rest(
        &self,
        context: &Context,
        factory: &redup_bootstrap_client::ClientFactory,
        server_version: &str,
    ) -> Result<()> {
        let host = self.address.host().to_owned();
        let mut port = self.address.port();
        let mut path = "/livez";
        if http_get(&host, port, path).await.is_err() {
            port = 8080;
            path = "/health";
            tracing::warn!("Auto changing port to 8080.");
            if http_get(&host, port, path).await.is_err() {
                return Err(Error::user(format!(
                    "REST endpoint on {host}:8080{path} is unavailable"
                )));
            }
        }
        tracing::info!("Status: OK.");
        tracing::info!("Server version = {server_version}");
        tracing::info!("Startng rest benchmark...");
        let mut scores = Vec::new();
        let mut threads = 1_i32;
        while threads <= self.concurrency {
            let (score, errors) = rest_step(&host, port, path, threads, context).await;
            tracing::info!("{threads}-thread rate: {score:.2}rps, errors={errors}");
            scores.push(score);
            threads = threads.saturating_mul(2);
        }
        let _ = factory;
        if self.print {
            let rates: Vec<String> = scores.iter().map(|score| format!("{score:.0}")).collect();
            tracing::info!(
                "| {} | {} | {server_version} | {} |",
                today(),
                machine(),
                rates.join(" | ")
            );
        }
        Ok(())
    }
}

/// Одна ступень REST.
async fn rest_step(
    host: &str,
    port: u16,
    path: &str,
    threads: i32,
    context: &Context,
) -> (f64, u64) {
    let total = Arc::new(AtomicU64::new(0));
    let errors = Arc::new(AtomicU64::new(0));
    let started = Instant::now();
    let deadline = Duration::from_secs(5);
    let mut tasks = Vec::new();
    for _ in 0..threads {
        let host = host.to_owned();
        let path = path.to_owned();
        let total = Arc::clone(&total);
        let errors = Arc::clone(&errors);
        let context = context.clone();
        tasks.push(tokio::spawn(async move {
            while started.elapsed() < deadline && !context.is_cancelled() {
                match http_get(&host, port, &path).await {
                    Ok(()) => {
                        total.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(_) => {
                        errors.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }));
    }
    for task in tasks {
        let _ = task.await;
    }
    let rate =
        total.load(Ordering::Relaxed) as f64 / started.elapsed().as_secs_f64().max(f64::EPSILON);
    (rate, errors.load(Ordering::Relaxed))
}

/// Простой GET по HTTP/1.1.
async fn http_get(host: &str, port: u16, path: &str) -> std::result::Result<(), String> {
    let mut stream = tokio::time::timeout(
        Duration::from_secs(10),
        tokio::net::TcpStream::connect((host, port)),
    )
    .await
    .map_err(|_| "connection timed out".to_owned())?
    .map_err(|error| error.to_string())?;
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|error| error.to_string())?;
    let mut response = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), stream.read_to_end(&mut response))
        .await
        .map_err(|_| "response timed out".to_owned())?
        .map_err(|error| error.to_string())?;
    let first = response
        .split(|byte| *byte == b'\n')
        .next()
        .map(|line| String::from_utf8_lossy(line).into_owned())
        .unwrap_or_default();
    if first.contains(" 2") {
        Ok(())
    } else {
        Err(first)
    }
}

/// Версия утилиты без одного хвостового `.0`.
fn version_without_patch() -> String {
    let version = env!("CARGO_PKG_VERSION");
    version.strip_suffix(".0").unwrap_or(version).to_owned()
}

/// Версия инстанса; при ошибке — `unknown`.
async fn instance_version(
    factory: &redup_bootstrap_client::ClientFactory,
    address: &Address,
    context: &Context,
) -> String {
    let Ok(mut info) = factory.info(address) else {
        return "unknown".to_owned();
    };
    match info.explain(&call_context(context)).await {
        Ok(info) => info
            .bootstrap
            .map_or_else(|| "unknown".to_owned(), |value| value.version),
        Err(error) => {
            tracing::error!("Failed to get info about bootstrap instance. Ex={error}");
            "unknown".to_owned()
        }
    }
}

/// Текущая дата `yyyy.MM.dd`.
fn today() -> String {
    let moment = time::OffsetDateTime::now_utc();
    format!(
        "{:04}.{:02}.{:02}",
        moment.year(),
        u8::from(moment.month()),
        moment.day()
    )
}

/// Имя машины.
fn machine() -> String {
    std::env::var("HOSTNAME").unwrap_or_else(|_| "unknown".to_owned())
}
