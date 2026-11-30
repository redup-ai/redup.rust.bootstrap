//! Зонд брокера: состояние соединения и blocked.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use redup_bootstrap::{Counter, Observation, Probe, ProbeSettings, async_trait};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::connection::ConnectionManager;

/// Зонд зависимости `rabbitmq:{vhost}`.
///
/// Проверяет соединение модуля: открыто и не заблокировано брокером. Неудача считается один
/// раз на серию, чтобы отказ не заливал журнал.
pub(crate) struct MqProbe {
    connection: Arc<ConnectionManager>,
    failures: Counter,
    healthy: AtomicBool,
}

impl MqProbe {
    /// Зонд соединения `connection`; неудачи считаются в `failures`.
    pub(crate) fn new(connection: Arc<ConnectionManager>, failures: Counter) -> Self {
        Self {
            connection,
            failures,
            healthy: AtomicBool::new(true),
        }
    }

    /// Одна проверка; `None` — отмена.
    async fn check(&self, timeout: Duration, token: &CancellationToken) -> Option<Observation> {
        let attempt = self.connection.probe();
        tokio::select! {
            biased;
            _ = token.cancelled() => None,
            result = tokio::time::timeout(timeout, attempt) => Some(match result {
                Ok(Ok(true)) => Observation::up(),
                Ok(Ok(false)) => Observation::down("the connection is closed or blocked by the broker"),
                Ok(Err(error)) => Observation::down(error.to_string()),
                Err(_) => Observation::down("the probe did not finish within the timeout"),
            }),
        }
    }

    fn report(&self, observation: &Observation) {
        if observation.is_available() {
            if !self.healthy.swap(true, Ordering::AcqRel) {
                tracing::info!("RabbitMQ probe recovered");
            }
            return;
        }
        self.failures.increment(1);
        if self.healthy.swap(false, Ordering::AcqRel) {
            tracing::warn!(
                error = observation.error().unwrap_or("unknown"),
                "RabbitMQ probe failed"
            );
        }
    }
}

#[async_trait]
impl Probe for MqProbe {
    async fn run(
        &self,
        settings: &ProbeSettings,
        states: watch::Sender<Observation>,
        token: CancellationToken,
    ) {
        loop {
            if token.is_cancelled() {
                return;
            }
            let Some(observation) = self.check(settings.timeout(), &token).await else {
                return;
            };
            self.report(&observation);
            states.send_if_modified(|current| {
                if *current == observation {
                    false
                } else {
                    *current = observation.clone();
                    true
                }
            });
            if token.is_cancelled() {
                return;
            }
            tokio::select! {
                _ = token.cancelled() => return,
                _ = tokio::time::sleep(settings.pull_delay()) => {}
            }
        }
    }
}
