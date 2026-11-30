//! Слушатель инфраструктурных путей.

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::serve::{Listener as _, ListenerExt as _};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::info_source::InfoSource;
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
    /// Открывает порт `port` на хосте `host` и начинает отвечать на запросы роутером `router`.
    /// Порт 0 выбирает свободный порт — адрес сообщает [`Listener::address`]. `what` — название
    /// слушателя в журнале.
    pub(crate) async fn bind(
        host: &str,
        port: u16,
        router: Router,
        what: &'static str,
    ) -> Result<Self, io::Error> {
        let address = resolve(host, port).await?;
        let listener = tokio::net::TcpListener::bind(address).await?;
        // HTTP/2 сам группирует сообщения в кадры; задержка Нейгла только добавляет задержку
        // малым ответам (до 40 мс на паре «ответ — подтверждение»).
        let listener = listener.tap_io(|stream| {
            if let Err(error) = stream.set_nodelay(true) {
                tracing::debug!(%error, "cannot enable TCP_NODELAY on an accepted connection");
            }
        });
        let address = listener.local_addr()?;
        let shutdown = CancellationToken::new();
        let stopped = shutdown.clone();
        let task = tokio::spawn(async move {
            let stopped = async move { stopped.cancelled_owned().await };
            // Адрес соединения нужен границе gRPC для дампов и доступен всем поверхностям.
            let make = router.into_make_service_with_connect_info::<SocketAddr>();
            let serving = axum::serve(listener, make).with_graceful_shutdown(stopped);
            if let Err(error) = serving.await {
                tracing::error!(%error, listener = what, "the listener stopped with an error");
            }
        });
        tracing::info!(%address, listener = what, "the listener is up");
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

async fn resolve(host: &str, port: u16) -> io::Result<SocketAddr> {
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
