//! Тестовая обвязка двигателя зависимостей: управляемые зонды, ожидания состояния и счётчики
//! переходов.

#![allow(clippy::unwrap_used, clippy::expect_used)]
// Часть обвязки используется не каждым тестовым крейтом.
#![allow(dead_code)]
// В тестовом модуле `pub` лишь для удобства ссылок между файлами tests/.
#![allow(unreachable_pub)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use redup_abstractions::{Dependency, DependencyInfo, Observation, Probe, ProbeSettings};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// Зонд, наблюдения которого задаёт тест: канал хранится у зонда и по команде теста наблюдение
/// пересылается в канал зависимости, пока токен зонда не отменён.
#[derive(Clone)]
pub struct TestProbe {
    inner: Arc<Inner>,
}

struct Inner {
    control: watch::Sender<Observation>,
    kill: CancellationToken,
}

impl TestProbe {
    /// Зонд с наблюдением «ещё не проверялся».
    pub fn new() -> Self {
        let (control, _) = watch::channel(Observation::unknown());
        Self {
            inner: Arc::new(Inner {
                control,
                kill: CancellationToken::new(),
            }),
        }
    }

    /// Задать наблюдение соседа.
    pub fn set(&self, observation: Observation) {
        self.inner.control.send_replace(observation);
    }

    /// Сообщить соседа доступным.
    pub fn up(&self) {
        self.set(Observation::up());
    }

    /// Сообщить соседа недоступным.
    pub fn down(&self) {
        self.set(Observation::down("neighbor is down"));
    }

    /// Заставить зонд закончиться самому, без отмены его токена: отказ зонда.
    pub fn kill(&self) {
        self.inner.kill.cancel();
    }
}

#[async_trait::async_trait]
impl Probe for TestProbe {
    async fn run(
        &self,
        _settings: &ProbeSettings,
        states: watch::Sender<Observation>,
        token: CancellationToken,
    ) {
        let mut control = self.inner.control.subscribe();
        loop {
            let observation = control.borrow().clone();
            states.send_if_modified(|current| {
                if *current == observation {
                    false
                } else {
                    *current = observation.clone();
                    true
                }
            });
            tokio::select! {
                biased;
                _ = token.cancelled() => return,
                _ = self.inner.kill.cancelled() => return,
                changed = control.changed() => {
                    if changed.is_err() {
                        return;
                    }
                }
            }
        }
    }
}

/// Зонд, который заканчивается сразу, без отмены своего токена: отказ зонда.
pub struct SelfStoppingProbe;

#[async_trait::async_trait]
impl Probe for SelfStoppingProbe {
    async fn run(
        &self,
        _settings: &ProbeSettings,
        _states: watch::Sender<Observation>,
        _token: CancellationToken,
    ) {
    }
}

/// Счётчик смен состояния зависимости: задача при регистрации подписывается на канал и считает
/// реальные переходы, не схлопнутые каналом.
pub struct TransitionCount {
    total: Arc<AtomicUsize>,
    calls: Arc<AtomicUsize>,
}

impl TransitionCount {
    /// Начать считать смены состояния зависимости.
    pub fn new(dependency: &Dependency) -> Self {
        let total = Arc::new(AtomicUsize::new(0));
        let mut changes = dependency.subscribe();
        let counter = Arc::clone(&total);
        tokio::spawn(async move {
            let mut last = changes.borrow().state();
            loop {
                match changes.changed().await {
                    Ok(()) => {
                        let state = changes.borrow().state();
                        if state != last {
                            last = state;
                            counter.fetch_add(1, Ordering::SeqCst);
                        }
                    }
                    Err(_) => return,
                }
            }
        });
        Self {
            total,
            calls: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Число смен состояния с момента подписки.
    pub fn total(&self) -> usize {
        self.total.load(Ordering::SeqCst)
    }

    /// Увеличить счётчик вызовов проверки (для проб на функциях).
    pub fn note_call(&self) {
        self.calls.fetch_add(1, Ordering::SeqCst);
    }

    /// Число вызовов проверки.
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

/// Дождаться состояния зависимости на виртуальном времени.
pub async fn wait_state(
    dependency: &Dependency,
    expected: redup_abstractions::DependencyState,
) -> DependencyInfo {
    wait_for(dependency, |info| info.state() == expected).await
}

/// Дождаться значения признака влияния зависимости на старт.
pub async fn wait_gating(dependency: &Dependency, expected: bool) -> DependencyInfo {
    wait_for(dependency, |info| info.gating() == expected).await
}

/// Дождаться последней ошибки зависимости с указанным текстом.
pub async fn wait_error(dependency: &Dependency, expected: &str) -> DependencyInfo {
    wait_for(dependency, |info| info.last_error() == Some(expected)).await
}

/// Дождаться сведений о зависимости, удовлетворяющих условию.
async fn wait_for(
    dependency: &Dependency,
    condition: impl Fn(&DependencyInfo) -> bool,
) -> DependencyInfo {
    let mut changes = dependency.subscribe();
    tokio::time::timeout(Duration::from_secs(120), async {
        loop {
            let info = changes.borrow().clone();
            if condition(&info) {
                return info;
            }
            changes
                .changed()
                .await
                .expect("dependency channel stays open");
        }
    })
    .await
    .expect("condition is reached in virtual time")
}

/// Прокрутить виртуальное время чуть-чуть и дать задачам дообработаться.
pub async fn settle(steps: usize) {
    for _ in 0..steps {
        tokio::time::advance(Duration::from_millis(1)).await;
        for _ in 0..5 {
            tokio::task::yield_now().await;
        }
    }
}
