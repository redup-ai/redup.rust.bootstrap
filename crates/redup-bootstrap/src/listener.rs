//! Слушатель инфраструктурных путей.

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::info_source::InfoSource;
use crate::rest_config::RestConfig;
use crate::snapshot::Snapshot;
use crate::telemetry::Telemetry;

/// Слушатель инфраструктурных путей на одном порту. Отвечает, пока не остановлен.
pub(crate) struct Listener {
    address: SocketAddr,
    shutdown: CancellationToken,
    task: JoinHandle<()>,
}

/// Источник снимка состояния: читает его на каждый запрос.
pub(crate) type SnapshotSource = Arc<dyn Fn() -> Snapshot + Send + Sync>;

/// Состояние роутера слушателя: откуда обработчики берут ответы.
#[derive(Clone)]
pub(crate) struct Routes {
    pub(crate) snapshot: SnapshotSource,
    pub(crate) telemetry: Arc<Telemetry>,
    pub(crate) info: Arc<InfoSource>,
}

impl axum::extract::FromRef<Routes> for SnapshotSource {
    fn from_ref(routes: &Routes) -> Self {
        routes.snapshot.clone()
    }
}

impl Listener {
    /// Открывает порт и начинает отвечать на запросы. Порт 0 выбирает свободный порт — адрес
    /// сообщает [`Listener::address`].
    pub(crate) async fn bind(config: &RestConfig, routes: Routes) -> Result<Self, io::Error> {
        let address = resolve(config).await?;
        let listener = tokio::net::TcpListener::bind(address).await?;
        let address = listener.local_addr()?;
        let shutdown = CancellationToken::new();
        let stopped = shutdown.clone();
        let router = crate::routes::router(routes);
        let task = tokio::spawn(async move {
            let stopped = async move { stopped.cancelled_owned().await };
            let serving = axum::serve(listener, router).with_graceful_shutdown(stopped);
            if let Err(error) = serving.await {
                tracing::error!(%error, "the REST listener stopped with an error");
            }
        });
        tracing::info!(%address, "the REST listener is up");
        Ok(Self {
            address,
            shutdown,
            task,
        })
    }

    /// Адрес, на котором слушатель принимает соединения.
    pub(crate) fn address(&self) -> SocketAddr {
        self.address
    }

    /// Прекращает принимать соединения и ждёт ответов на начатые запросы.
    pub(crate) async fn shutdown(self) {
        self.shutdown.cancel();
        let _ = self.task.await;
    }
}

async fn resolve(config: &RestConfig) -> io::Result<SocketAddr> {
    let host = config.host();
    let port = config.port();
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(SocketAddr::new(ip, port));
    }
    let mut addresses = tokio::net::lookup_host((host, port)).await?;
    addresses.next().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("host '{host}' is not resolved"),
        )
    })
}
