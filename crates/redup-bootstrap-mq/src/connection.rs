//! Соединение с брокером: открытие, восстановление, события и зонд.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::StreamExt;
use lapin::{Connection, Event};
use redup_bootstrap::Health;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::config::MqConfig;
use crate::error::MqError;
use crate::metrics::MqMetrics;

/// Шаг ожидания открытого соединения.
const WAIT_STEP: Duration = Duration::from_millis(200);
/// Предел закрытия соединения при остановке.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);

/// Соединение модуля с брокером.
///
/// Восстановление соединения выполняет клиент; менеджер открывает соединение, следит за
/// событиями (потеря, восстановление, blocked) и заменяет соединение, закрытое не в
/// восстановлении.
pub(crate) struct ConnectionManager {
    config: Arc<MqConfig>,
    connection_name: String,
    metrics: Arc<MqMetrics>,
    health: Health,
    token: CancellationToken,
    connection: tokio::sync::Mutex<Option<Arc<Connection>>>,
    events: Mutex<Option<JoinHandle<()>>>,
    blocked: AtomicBool,
    closed: AtomicBool,
    recoveries: AtomicU64,
    last_error: Mutex<Option<String>>,
}

impl ConnectionManager {
    /// Менеджер соединения; событийный цикл запускается вместе с первым соединением.
    pub(crate) fn new(
        config: Arc<MqConfig>,
        connection_name: String,
        metrics: Arc<MqMetrics>,
        health: Health,
        token: CancellationToken,
    ) -> Arc<Self> {
        Arc::new(Self {
            config,
            connection_name,
            metrics,
            health,
            token,
            connection: tokio::sync::Mutex::new(None),
            events: Mutex::new(None),
            blocked: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            recoveries: AtomicU64::new(0),
            last_error: Mutex::new(None),
        })
    }

    /// Имя соединения.
    pub(crate) fn connection_name(&self) -> &str {
        &self.connection_name
    }

    /// Брокер держит соединение в blocked.
    pub(crate) fn blocked(&self) -> bool {
        self.blocked.load(Ordering::Acquire)
    }

    /// Число успешных восстановлений.
    pub(crate) fn recoveries(&self) -> u64 {
        self.recoveries.load(Ordering::Relaxed)
    }

    /// Соединение закрыто остановкой модуля.
    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// Описание состояния для сведений о модуле.
    pub(crate) fn describe(&self) -> String {
        let state = self
            .connection
            .try_lock()
            .ok()
            .and_then(|slot| {
                slot.as_ref().map(|connection| {
                    let status = connection.status();
                    if status.connected() {
                        "open"
                    } else if status.reconnecting() {
                        "recovering"
                    } else if status.connecting() {
                        "connecting"
                    } else if status.closing() || status.closed() {
                        "closed"
                    } else {
                        "failed"
                    }
                })
            })
            .unwrap_or(if self.is_closed() {
                "closed"
            } else {
                "not opened"
            });
        let mut text = format!(
            "{state}, {} (name '{}', recoveries {})",
            self.config.describe(),
            self.connection_name,
            self.recoveries()
        );
        if self.blocked() {
            text.push_str(", BLOCKED by the broker");
        }
        if state != "open"
            && let Some(error) = lock(&self.last_error).as_deref()
        {
            text.push_str(", last error: ");
            text.push_str(error);
        }
        text
    }

    /// Открыть соединение, если его нет; в восстановлении — [`MqError::NotReady`].
    ///
    /// # Ошибки
    ///
    /// [`MqError::Connect`] — соединение не установлено; [`MqError::Timeout`] — установление
    /// не уложилось в `mq.connectTimeout`; [`MqError::NotReady`] — соединение восстанавливается;
    /// [`MqError::Closed`] — модуль остановлен.
    pub(crate) async fn ensure_open(self: &Arc<Self>) -> Result<Arc<Connection>, MqError> {
        if self.is_closed() {
            return Err(MqError::Closed);
        }
        let mut slot = self.connection.lock().await;
        if let Some(connection) = slot.as_ref() {
            let status = connection.status();
            if status.connected() {
                return Ok(Arc::clone(connection));
            }
            if status.reconnecting() || status.connecting() {
                return Err(MqError::NotReady(format!(
                    "the RabbitMQ connection {} is reconnecting",
                    self.config.describe()
                )));
            }
            if let Some(stale) = slot.take() {
                self.stop_events();
                drop(stale);
            }
        }
        let uri = self.config.uri();
        let connect = Connection::connect(
            &uri,
            self.config.connection_properties(&self.connection_name),
        );
        let connection = match tokio::time::timeout(self.config.connect_timeout(), connect).await {
            Ok(Ok(connection)) => connection,
            Ok(Err(error)) => return Err(MqError::Connect(error)),
            Err(_) => {
                return Err(MqError::Timeout {
                    operation: "RabbitMQ connection",
                    limit: self.config.connect_timeout(),
                });
            }
        };
        tracing::info!(
            connection = self.config.describe(),
            name = self.connection_name,
            "RabbitMQ connection is open"
        );
        let connection = Arc::new(connection);
        *slot = Some(Arc::clone(&connection));
        drop(slot);
        self.spawn_events(&connection);
        Ok(connection)
    }

    /// Дождаться открытого соединения в пределах `limit`.
    ///
    /// # Ошибки
    ///
    /// [`MqError::Timeout`] — соединение не открылось за `limit`; [`MqError::Cancelled`] — токен
    /// отменён; [`MqError::Closed`] — модуль остановлен.
    pub(crate) async fn wait_open(
        self: &Arc<Self>,
        limit: Duration,
        token: &CancellationToken,
    ) -> Result<Arc<Connection>, MqError> {
        let started = std::time::Instant::now();
        loop {
            if token.is_cancelled() {
                return Err(MqError::Cancelled);
            }
            match self.ensure_open().await {
                Ok(connection) => return Ok(connection),
                Err(MqError::Closed) => return Err(MqError::Closed),
                Err(error) => {
                    if started.elapsed() >= limit {
                        return Err(MqError::Timeout {
                            operation: "RabbitMQ connection",
                            limit,
                        });
                    }
                    tracing::debug!(error = %error, "the RabbitMQ connection is not open yet");
                }
            }
            tokio::select! {
                _ = token.cancelled() => return Err(MqError::Cancelled),
                _ = tokio::time::sleep(WAIT_STEP) => {}
            }
        }
    }

    /// Проверить брокера: соединение открыто и не заблокировано.
    ///
    /// # Ошибки
    ///
    /// Ошибка открытия соединения; [`MqError::Closed`] — модуль остановлен.
    pub(crate) async fn probe(self: &Arc<Self>) -> Result<bool, MqError> {
        if self.is_closed() {
            return Err(MqError::Closed);
        }
        let connection = self.ensure_open().await?;
        Ok(connection.status().connected() && !self.blocked())
    }

    /// Закрыть соединение и остановить событийный цикл.
    pub(crate) async fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.stop_events();
        let connection = self.connection.lock().await.take();
        let Some(connection) = connection else {
            return;
        };
        if connection.status().connected() {
            let close = connection.close(200, "service shutdown".into());
            if tokio::time::timeout(CLOSE_TIMEOUT, close).await.is_err() {
                tracing::warn!("the RabbitMQ connection did not close within {CLOSE_TIMEOUT:?}");
            }
        }
        drop(connection);
    }

    fn stop_events(&self) {
        if let Some(task) = lock(&self.events).take() {
            task.abort();
        }
    }

    /// Следить за событиями соединения: восстановление, blocked и потеря.
    fn spawn_events(self: &Arc<Self>, connection: &Arc<Connection>) {
        let mut events = connection.events_listener();
        let this = Arc::clone(self);
        let task = tokio::spawn(async move {
            let mut first = true;
            loop {
                tokio::select! {
                    biased;
                    _ = this.token.cancelled() => return,
                    event = events.next() => {
                        let Some(event) = event else {
                            return;
                        };
                        this.on_event(event, &mut first);
                    }
                }
            }
        });
        let mut slot = lock(&self.events);
        if let Some(previous) = slot.replace(task) {
            previous.abort();
        }
    }

    fn on_event(&self, event: Event, first: &mut bool) {
        match event {
            Event::Connected => {
                if *first {
                    *first = false;
                } else {
                    let recoveries = self.recoveries.fetch_add(1, Ordering::Relaxed) + 1;
                    self.metrics.connection_recoveries.increment(1);
                    self.health.clear_problem("connection");
                    *lock(&self.last_error) = None;
                    tracing::info!(
                        connection = self.config.describe(),
                        recoveries,
                        "RabbitMQ connection is recovered"
                    );
                }
            }
            Event::ConnectionBlocked(reason) => {
                self.blocked.store(true, Ordering::Release);
                self.metrics.set_blocked(true);
                self.health.problem(
                    "blocked",
                    format!("the broker blocked the connection: {reason}"),
                );
                tracing::warn!(
                    connection = self.config.describe(),
                    reason,
                    "the broker blocked the RabbitMQ connection: publications will stall"
                );
            }
            Event::ConnectionUnblocked => {
                self.blocked.store(false, Ordering::Release);
                self.metrics.set_blocked(false);
                self.health.clear_problem("blocked");
                tracing::info!(
                    connection = self.config.describe(),
                    "the broker unblocked the RabbitMQ connection"
                );
            }
            Event::Error(error) => {
                let connected = self
                    .connection
                    .try_lock()
                    .ok()
                    .and_then(|slot| {
                        slot.as_ref()
                            .map(|connection| connection.status().connected())
                    })
                    .unwrap_or(false);
                if connected {
                    tracing::debug!(error = %error, "RabbitMQ channel error");
                    return;
                }
                if self.is_closed() {
                    return;
                }
                let text = error.to_string();
                let mut last = lock(&self.last_error);
                if last.as_deref() != Some(text.as_str()) {
                    tracing::warn!(
                        connection = self.config.describe(),
                        error = %text,
                        "RabbitMQ connection is lost; the client is recovering"
                    );
                    *last = Some(text.clone());
                }
                drop(last);
                self.health.problem(
                    "connection",
                    format!("RabbitMQ connection lost ({text}), recovering"),
                );
            }
            Event::SendFlow(active) => {
                tracing::debug!(active, "RabbitMQ send flow changed");
            }
            _ => {}
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
