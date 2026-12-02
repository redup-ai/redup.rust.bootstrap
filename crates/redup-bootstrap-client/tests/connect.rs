//! Установление соединения: общий бюджет, повторы и отдельный срок вызова.

#![allow(clippy::expect_used)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use redup_bootstrap_client::{ClientConfig, ClientFactory, NoLoad, Settings};
use redup_bootstrap_grpc::CallContext;
use redup_bootstrap_grpc::contracts::grpc::health::v1::health_check_response::ServingStatus;
use redup_bootstrap_grpc::contracts::grpc::health::v1::health_server::{Health, HealthServer};
use redup_bootstrap_grpc::contracts::grpc::health::v1::{HealthCheckRequest, HealthCheckResponse};
use redup_config::{Source, load};
use redup_primitives::Address;
use tokio::net::TcpListener;
use tokio_stream::wrappers::TcpListenerStream;
use tonic::{Request, Response, Status};

/// Служба проверки состояния: любой вызов отвечает `SERVING`.
struct HealthStub;

#[tonic::async_trait]
impl Health for HealthStub {
    async fn check(
        &self,
        _request: Request<HealthCheckRequest>,
    ) -> Result<Response<HealthCheckResponse>, Status> {
        Ok(Response::new(HealthCheckResponse {
            status: ServingStatus::Serving as i32,
        }))
    }
}

/// Свободный порт: слушатель закрывается сразу, порт отдаётся серверу позже.
fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the free port");
    listener.local_addr().expect("the local address").port()
}

/// Запускает службу проверки на `port` после паузы `delay`.
async fn serve(port: u16, delay: Duration) {
    tokio::time::sleep(delay).await;
    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .expect("the test listener");
    tonic::transport::Server::builder()
        .add_service(HealthServer::new(HealthStub))
        .serve_with_incoming(TcpListenerStream::new(listener))
        .await
        .expect("the test health server");
}

/// Настройки клиента с бюджетом соединения и сроком одиночного вызова.
fn settings(connect: Duration, unary: Duration) -> Settings {
    let directory = tempfile::tempdir().expect("the temporary directory");
    std::fs::write(
        directory.path().join("config.yaml"),
        format!("client:\n  connectTimeout: {}ms\n", connect.as_millis()),
    )
    .expect("the configuration file");
    let channel = load::<ClientConfig>(&Source::directory(directory.path()))
        .expect("the client configuration")
        .value;
    Settings {
        channel,
        unary_timeout: unary,
        ..Settings::default()
    }
}

/// Клиент проверки к адресу `port`.
fn health(port: u16, connect: Duration, unary: Duration) -> redup_bootstrap_client::HealthClient {
    let factory = ClientFactory::new(settings(connect, unary), Arc::new(NoLoad));
    let address = Address::parse(&format!("127.0.0.1:{port}")).expect("the address");
    factory.health(&address).expect("the health client")
}

#[tokio::test]
async fn a_call_waits_for_a_connection_within_the_budget() {
    let port = free_port();
    let server = tokio::spawn(serve(port, Duration::from_millis(300)));
    let mut health = health(port, Duration::from_secs(1), Duration::from_secs(5));

    let response = health
        .check(&CallContext::root(), "service")
        .await
        .expect("the call waits for the server");
    assert_eq!(response.status, ServingStatus::Serving as i32);
    server.abort();
}

#[tokio::test]
async fn a_down_dependency_fails_after_the_connect_budget() {
    let port = free_port();
    let mut health = health(port, Duration::from_millis(300), Duration::from_secs(5));

    let started = Instant::now();
    let error = health
        .check(&CallContext::root(), "service")
        .await
        .expect_err("the connection is refused");
    let elapsed = started.elapsed();
    assert_eq!(error.code(), tonic::Code::Unavailable, "{error}");
    assert!(
        elapsed >= Duration::from_millis(250),
        "the budget was not used: {elapsed:?}"
    );
    assert!(elapsed < Duration::from_secs(3), "{elapsed:?}");
}

#[tokio::test]
async fn the_call_deadline_wins_over_the_connect_budget() {
    let port = free_port();
    let mut health = health(port, Duration::from_secs(2), Duration::from_millis(150));

    let started = Instant::now();
    let error = health
        .check(&CallContext::root(), "service")
        .await
        .expect_err("the call deadline is shorter than the connect budget");
    let elapsed = started.elapsed();
    assert_eq!(error.code(), tonic::Code::DeadlineExceeded, "{error}");
    assert!(elapsed < Duration::from_secs(1), "{elapsed:?}");
}
