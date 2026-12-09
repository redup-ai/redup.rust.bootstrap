//! Проверки TLS: канал проверяет сертификат сервера по корням доверия и шифрует соединение.
//!
//! Сертификаты в `testdata/tls` созданы для проверок: самоподписанный CA, подписанный им
//! серверный сертификат `localhost`/`127.0.0.1` и ключ сервера. Действуют до 2126 года.

use std::sync::Arc;
use std::time::Duration;

use redup_bootstrap_grpc::CallContext;
use redup_bootstrap_grpc::contracts::grpc::health::v1::health_check_response::ServingStatus;
use redup_bootstrap_grpc::contracts::grpc::health::v1::health_server::{Health, HealthServer};
use redup_bootstrap_grpc::contracts::grpc::health::v1::{HealthCheckRequest, HealthCheckResponse};
use redup_primitives::Address;
use tonic::transport::server::TcpIncoming;
use tonic::transport::{Certificate, Identity, Server, ServerTlsConfig};
use tonic::{Request, Response, Status};

use crate::factory::{ClientFactory, Settings};
use crate::load::NoLoad;

/// Корневой сертификат тестового CA.
const CA: &str = include_str!("../testdata/tls/ca.pem");
/// Серверный сертификат, подписанный тестовым CA.
const SERVER_CERT: &str = include_str!("../testdata/tls/server.pem");
/// Ключ тестового сервера.
const SERVER_KEY: &str = include_str!("../testdata/tls/server.key");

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

/// Настройки клиента: одна попытка подключения без бюджета повторов.
fn settings() -> Settings {
    let directory = tempfile::tempdir().expect("the temporary directory");
    std::fs::write(
        directory.path().join("config.yaml"),
        "client:\n  connectTimeout: ~\n",
    )
    .expect("the configuration file");
    let channel = redup_config::load::<crate::ClientConfig>(&redup_config::Source::directory(
        directory.path(),
    ))
    .expect("the client configuration")
    .value;
    Settings {
        channel,
        unary_timeout: Duration::from_secs(5),
        ..Settings::default()
    }
}

/// Устанавливает криптопровайдер ring по умолчанию.
///
/// При сборке со всеми возможностями включены оба провайдера rustls (ring у tonic, aws-lc-rs
/// у lapin); серверные настройки tonic в этом случае провайдера не выбирают и паникуют.
fn install_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// Запускает TLS-сервер проверки состояния на свободном порту.
async fn serve_tls() -> (
    Address,
    tokio::task::JoinHandle<Result<(), tonic::transport::Error>>,
) {
    install_provider();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the test listener");
    let address = listener.local_addr().expect("the local address");
    let tls = ServerTlsConfig::new().identity(Identity::from_pem(SERVER_CERT, SERVER_KEY));
    let server = Server::builder()
        .tls_config(tls)
        .expect("the server TLS configuration")
        .add_service(HealthServer::new(HealthStub))
        .serve_with_incoming(TcpIncoming::from(listener));
    let task = tokio::spawn(server);
    let address = Address::parse(&format!("https://{address}")).expect("the TLS address");
    (address, task)
}

#[tokio::test]
async fn a_tls_channel_trusts_a_known_root() {
    let (address, server) = serve_tls().await;
    let mut factory = ClientFactory::new(settings(), Arc::new(NoLoad));
    factory.extra_root = Some(Certificate::from_pem(CA));
    let mut health = factory.health(&address).expect("the health client");
    let response = health
        .check(&CallContext::root(), "service")
        .await
        .expect("the TLS connection passes");
    assert_eq!(response.status, ServingStatus::Serving as i32);
    server.abort();
}

#[tokio::test]
async fn a_tls_channel_rejects_an_untrusted_certificate() {
    let (address, server) = serve_tls().await;
    let factory = ClientFactory::new(settings(), Arc::new(NoLoad));
    let mut health = factory.health(&address).expect("the health client");
    let error = health
        .check(&CallContext::root(), "service")
        .await
        .expect_err("the certificate is not trusted");
    assert_eq!(error.code(), tonic::Code::Unavailable, "{error}");
    server.abort();
}
