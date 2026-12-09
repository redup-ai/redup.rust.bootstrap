//! Сжатие ответов: клиент фабрики принимает gzip, которым сосед сжимает ответы.
//!
//! Пустой ответ `google.protobuf.Empty` проверяется отдельно: в C#-бутстрапе (3.23) сервер
//! помечал его сжатым, а тело писал пустым, и клиенты падали на распаковке.

#![allow(clippy::expect_used)]

use std::sync::Arc;

use redup_bootstrap_client::{ClientFactory, NoLoad, Settings};
use redup_bootstrap_grpc::CallContext;
use redup_bootstrap_grpc::contracts::grpc::health::v1::health_check_response::ServingStatus;
use redup_bootstrap_grpc::contracts::grpc::health::v1::health_client::HealthClient;
use redup_bootstrap_grpc::contracts::grpc::health::v1::health_server::{Health, HealthServer};
use redup_bootstrap_grpc::contracts::grpc::health::v1::{HealthCheckRequest, HealthCheckResponse};
use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::HaltCommand;
use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::control_client::ControlClient;
use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::control_server::{
    Control, ControlServer,
};
use redup_primitives::Address;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio_stream::wrappers::TcpListenerStream;
use tonic::codec::CompressionEncoding;
use tonic::{Request, Response, Status};

/// Служба проверки состояния: отвечает `SERVING`.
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

/// Служба управления: `Halt` отвечает пустым `google.protobuf.Empty`.
struct ControlStub;

#[tonic::async_trait]
impl Control for ControlStub {
    async fn halt(&self, _request: Request<HaltCommand>) -> Result<Response<()>, Status> {
        Ok(Response::new(()))
    }
}

/// Поднимает службы на свободном порту; ответы сжимаются gzip.
async fn serve() -> (u16, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the test listener");
    let port = listener.local_addr().expect("the local address").port();
    let health = HealthServer::new(HealthStub).send_compressed(CompressionEncoding::Gzip);
    let control = ControlServer::new(ControlStub).send_compressed(CompressionEncoding::Gzip);
    let task = tokio::spawn(async move {
        tonic::transport::Server::builder()
            .add_service(health)
            .add_service(control)
            .serve_with_incoming(TcpListenerStream::new(listener))
            .await
            .expect("the test server");
    });
    (port, task)
}

/// Фабрика с умолчаниями: сжатие запросов и ответов включено.
fn factory() -> ClientFactory {
    ClientFactory::new(Settings::default(), Arc::new(NoLoad))
}

#[tokio::test]
async fn a_gzip_response_is_accepted() {
    let (port, server) = serve().await;
    let address = Address::parse(&format!("127.0.0.1:{port}")).expect("the address");
    let generated = factory()
        .generated_configured(&address, HealthClient::new)
        .expect("the generated client");

    let response = generated
        .unary(
            "/grpc.health.v1.Health/Check",
            &CallContext::root(),
            Request::new(HealthCheckRequest::default()),
            |mut client, request| async move { client.check(request).await },
        )
        .await
        .expect("the gzip response is accepted");

    assert_eq!(response.get_ref().status, ServingStatus::Serving as i32);
    assert_eq!(
        response
            .metadata()
            .get("grpc-encoding")
            .and_then(|value| value.to_str().ok()),
        Some("gzip"),
        "the server must compress the response"
    );
    server.abort();
}

#[tokio::test]
async fn an_empty_gzip_response_is_accepted() {
    let (port, server) = serve().await;
    let address = Address::parse(&format!("127.0.0.1:{port}")).expect("the address");
    let generated = factory()
        .generated_configured(&address, ControlClient::new)
        .expect("the generated client");

    let response = generated
        .unary(
            "/redup.bootstrap.v1.Control/Halt",
            &CallContext::root(),
            Request::new(HaltCommand::default()),
            |mut client, request| async move { client.halt(request).await },
        )
        .await
        .expect("the compressed empty response is accepted");

    assert_eq!(response.into_inner(), ());
    server.abort();
}
