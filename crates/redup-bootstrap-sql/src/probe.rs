//! Зонд базы: `SELECT 1` и семантика отсутствующей базы по политике наката.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use redup_bootstrap::{Counter, Observation, Probe, ProbeSettings, async_trait};
use sqlx::Connection;
use sqlx::postgres::PgConnection;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::config::SqlConfig;
use crate::init::SqlInit;
use crate::sqlstate;

/// Зонд зависимости `postgres:{database}`.
///
/// Подключается напрямую, а не через пул службы: ошибка сервера видна как есть (в частности,
/// `3D000`), а занятость пула прикладными запросами не превращает зависимость в недоступную.
pub(crate) struct SqlProbe {
    config: Arc<SqlConfig>,
    init: SqlInit,
    init_done: Arc<AtomicBool>,
    failures: Counter,
}

impl SqlProbe {
    /// Зонд базы `config`; `init_done` выставляется успешным накатом.
    pub(crate) fn new(
        config: Arc<SqlConfig>,
        init_done: Arc<AtomicBool>,
        failures: Counter,
    ) -> Self {
        let init = config.init();
        Self {
            config,
            init,
            init_done,
            failures,
        }
    }

    /// Одна попытка проверки; `None` — отмена.
    async fn check(&self, timeout: Duration, token: &CancellationToken) -> Option<Observation> {
        let attempt = async {
            let options = self.config.connection_options(
                self.config.database(),
                self.config.connect_timeout(),
                "redup-bootstrap-probe",
            );
            let mut connection = match PgConnection::connect_with(&options).await {
                Ok(connection) => connection,
                Err(error) => return self.classify(error),
            };
            match sqlx::query_scalar::<_, i32>("SELECT 1")
                .fetch_one(&mut connection)
                .await
            {
                Ok(_) => Observation::up(),
                Err(error) => self.classify(error),
            }
        };
        tokio::select! {
            biased;
            _ = token.cancelled() => None,
            result = tokio::time::timeout(timeout, attempt) => Some(match result {
                Ok(observation) => observation,
                Err(_) => Observation::down("the probe did not finish within the timeout"),
            }),
        }
    }

    /// Отказ пробы с учётом политики наката.
    fn classify(&self, error: sqlx::Error) -> Observation {
        if sqlstate::is_undefined_database(&error)
            && missing_database_counts_as_up(self.init, self.init_done.load(Ordering::Acquire))
        {
            return Observation::up();
        }
        Observation::down(error.to_string())
    }
}

#[async_trait]
impl Probe for SqlProbe {
    async fn run(
        &self,
        settings: &ProbeSettings,
        states: watch::Sender<Observation>,
        token: CancellationToken,
    ) {
        let mut healthy = true;
        loop {
            if token.is_cancelled() {
                return;
            }
            let Some(observation) = self.check(settings.timeout(), &token).await else {
                return;
            };
            if observation.is_available() {
                if !healthy {
                    tracing::info!(
                        database = self.config.database(),
                        "PostgreSQL probe recovered"
                    );
                }
                healthy = true;
            } else {
                self.failures.increment(1);
                if healthy {
                    tracing::warn!(
                        database = self.config.database(),
                        error = observation.error().unwrap_or("unknown"),
                        "PostgreSQL probe failed"
                    );
                }
                healthy = false;
            }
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

/// Считается ли отсутствие базы (`3D000`) успехом пробы.
///
/// `once` — до первого успешного наката: базу создаёт этот самый накат. `onEachReconnect` —
/// всегда: базу могли пересоздать, и схему нужно накатить заново. `none` — никогда: схему ведут
/// снаружи, и отсутствие базы — отказ.
pub(crate) fn missing_database_counts_as_up(init: SqlInit, init_done: bool) -> bool {
    match init {
        SqlInit::None => false,
        SqlInit::Once => !init_done,
        SqlInit::OnEachReconnect => true,
    }
}

#[cfg(test)]
mod tests {
    use super::missing_database_counts_as_up;
    use crate::init::SqlInit;

    #[test]
    fn missing_database_follows_the_init_policy() {
        assert!(!missing_database_counts_as_up(SqlInit::None, false));
        assert!(!missing_database_counts_as_up(SqlInit::None, true));
        assert!(missing_database_counts_as_up(SqlInit::Once, false));
        assert!(!missing_database_counts_as_up(SqlInit::Once, true));
        assert!(missing_database_counts_as_up(
            SqlInit::OnEachReconnect,
            false
        ));
        assert!(missing_database_counts_as_up(
            SqlInit::OnEachReconnect,
            true
        ));
    }
}
