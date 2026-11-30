//! Инструменты проверки служб: тестовый инстанс и подмены.
//!
//! Тестовый инстанс собирает и запускает платформу в процессе проверки на свободных портах.
//! Подмены дают службе зависимости без живого соседа: настоящий gRPC-сервер с выбранными
//! службами и зонд, доступность которого переключает проверка.

mod error;
mod fake_server;
mod switchable_probe;
mod test_instance;

pub use error::TestkitError;
pub use fake_server::{FakeServer, FakeServerBuilder};
pub use switchable_probe::{ProbeSwitch, SwitchableProbe};
pub use test_instance::{TestBuilder, TestInstance};

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use redup_abstractions::{Observation, Probe, ProbeSettings};
    use redup_bootstrap_grpc::contracts::grpc::health::v1::health_check_response::ServingStatus;
    use redup_bootstrap_grpc::contracts::grpc::health::v1::{
        HealthCheckRequest, HealthCheckResponse, health_client, health_server,
    };
    use tokio_util::sync::CancellationToken;

    use super::{FakeServer, SwitchableProbe, TestInstance};

    /// Конфигурация тестового инстанса: оба слушателя на свободных портах.
    const CONFIG: &str = "bootstrap:\n\
        \x20 rest:\n\
        \x20   host: 127.0.0.1\n\
        \x20   port: 0\n\
        \x20 grpc:\n\
        \x20   host: 127.0.0.1\n\
        \x20   port: 0\n\
        logs:\n\
        \x20 template: human\n";

    #[tokio::test]
    async fn a_test_instance_starts_and_stops() {
        let mut test = TestInstance::builder(CONFIG).expect("the builder").build();
        test.start().await.expect("the instance starts");
        assert!(test.address().is_some(), "the REST listener is up");
        assert!(test.grpc_address().is_some(), "the gRPC listener is up");
        test.stop().await;
    }

    #[tokio::test]
    async fn a_switchable_probe_reports_changes() {
        let (probe, switch) = SwitchableProbe::new(true);
        let (sender, mut states) = tokio::sync::watch::channel(Observation::unknown());
        let token = CancellationToken::new();
        let settings = ProbeSettings::new(Duration::from_millis(1), Duration::from_secs(1));
        let stopped = token.clone();
        let task = tokio::spawn(async move {
            probe.run(&settings, sender, stopped).await;
        });
        states.changed().await.expect("the first observation");
        assert!(states.borrow_and_update().is_available());
        switch.set(false);
        states.changed().await.expect("the failure");
        assert!(!states.borrow_and_update().is_available());
        switch.set(true);
        states.changed().await.expect("the recovery");
        assert!(states.borrow_and_update().is_available());
        token.cancel();
        task.await.expect("the probe stops");
    }

    /// Служба проверки состояния, всегда отвечающая `SERVING`.
    #[derive(Clone, Default)]
    struct Serving;

    #[tonic::async_trait]
    impl health_server::Health for Serving {
        async fn check(
            &self,
            _request: tonic::Request<HealthCheckRequest>,
        ) -> Result<tonic::Response<HealthCheckResponse>, tonic::Status> {
            Ok(tonic::Response::new(HealthCheckResponse {
                status: ServingStatus::Serving as i32,
            }))
        }
    }

    #[tokio::test]
    async fn a_fake_server_serves_a_generated_service() {
        let server = FakeServer::builder()
            .service(health_server::HealthServer::new(Serving))
            .start()
            .await
            .expect("the fake server starts");
        let mut client =
            health_client::HealthClient::connect(format!("http://{}", server.address()))
                .await
                .expect("the client connects");
        let response = client
            .check(HealthCheckRequest {
                service: String::new(),
            })
            .await
            .expect("the check")
            .into_inner();
        assert_eq!(response.status, ServingStatus::Serving as i32);
        server.shutdown().await;
    }
}
