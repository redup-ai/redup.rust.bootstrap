//! Сервер-подмена: настоящий gRPC-сервер с любыми сгенерированными службами.

use std::convert::Infallible;
use std::net::SocketAddr;

use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tonic::body::Body;
use tonic::codegen::Service;
use tonic::codegen::http::{Request, Response};
use tonic::server::NamedService;
use tonic::service::RoutesBuilder;

use crate::error::TestkitError;

/// Сборка сервера-подмены.
pub struct FakeServerBuilder {
    routes: RoutesBuilder,
}

impl FakeServerBuilder {
    /// Добавить сгенерированную службу.
    #[must_use]
    pub fn service<S>(mut self, service: S) -> Self
    where
        S: Service<Request<Body>, Response = Response<Body>, Error = Infallible>
            + NamedService
            + Clone
            + Send
            + Sync
            + 'static,
        S::Future: Send + 'static,
    {
        self.routes.add_service(service);
        self
    }

    /// Запустить сервер на свободном порту петлевого интерфейса.
    ///
    /// # Ошибки
    ///
    /// [`TestkitError::Io`] — порт не открылся.
    pub async fn start(self) -> Result<FakeServer, TestkitError> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let router = self.routes.routes().into_axum_router();
        let shutdown = CancellationToken::new();
        let stopped = shutdown.clone();
        let task = tokio::spawn(async move {
            let finished = async move { stopped.cancelled_owned().await };
            if let Err(error) = axum::serve(listener, router)
                .with_graceful_shutdown(finished)
                .await
            {
                tracing::debug!(%error, "the fake server stopped with an error");
            }
        });
        Ok(FakeServer {
            address,
            shutdown,
            task,
        })
    }
}

/// Запущенный сервер-подмена.
pub struct FakeServer {
    address: SocketAddr,
    shutdown: CancellationToken,
    task: JoinHandle<()>,
}

impl FakeServer {
    /// Пустая сборка сервера.
    pub fn builder() -> FakeServerBuilder {
        FakeServerBuilder {
            routes: RoutesBuilder::default(),
        }
    }

    /// Адрес, на котором сервер принимает соединения.
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Остановить сервер и дождаться остановки.
    pub async fn shutdown(self) {
        self.shutdown.cancel();
        let _ = self.task.await;
    }
}
