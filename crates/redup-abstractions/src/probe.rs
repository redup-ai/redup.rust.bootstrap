//! Зонд зависимости.

use std::time::Duration;

use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::observation::Observation;

/// Параметры одной проверки соседа: сколько она может длиться и когда её остановить.
#[derive(Debug, Clone)]
pub struct Attempt {
    timeout: Duration,
    token: CancellationToken,
}

impl Attempt {
    /// Проверка с пределом длительности и токеном остановки.
    pub fn new(timeout: Duration, token: CancellationToken) -> Self {
        Self { timeout, token }
    }

    /// Предел длительности проверки.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Токен, которым проверка останавливается.
    pub fn token(&self) -> &CancellationToken {
        &self.token
    }
}

/// Ритм и предел ожидания зонда.
#[derive(Debug, Clone, Copy)]
pub struct ProbeSettings {
    pull_delay: Duration,
    timeout: Duration,
}

impl ProbeSettings {
    /// Настройки: пауза между проверками и предел длительности одной проверки.
    pub fn new(pull_delay: Duration, timeout: Duration) -> Self {
        Self {
            pull_delay,
            timeout,
        }
    }

    /// Пауза между проверками.
    pub fn pull_delay(&self) -> Duration {
        self.pull_delay
    }

    /// Предел длительности одной проверки.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }
}

/// Зонд: следит за соседом и сообщает, доступен ли он.
///
/// Зонд работает до отмены токена. Каждое изменение записывается в канал. Канал хранит последнее
/// наблюдение, поэтому кратковременные колебания между чтениями не видны. Конец работы без отмены
/// означает отказ зонда: зависимость переходит в `Down`.
#[async_trait::async_trait]
pub trait Probe: Send + Sync {
    /// Следить за соседом до отмены `token`, записывая каждое изменение в `states`.
    async fn run(
        &self,
        settings: &ProbeSettings,
        states: watch::Sender<Observation>,
        token: CancellationToken,
    );
}
