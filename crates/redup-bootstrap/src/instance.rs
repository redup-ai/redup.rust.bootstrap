//! Инстанс службы: модули, слушатели и жизненный цикл.

use std::future::Future;
use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use redup_abstractions::{Health, Phase};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::apoptosis::Apoptosis;
use crate::bootstrap_config::BootstrapConfig;
use crate::entry::Entry;
use crate::error::Error;
use crate::halt::{Halt, Stop};
use crate::listener::{Listener, SnapshotSource};
use crate::memory;
use crate::panic_error::Panic;
use crate::signals;
use crate::snapshot::{ModuleSnapshot, Snapshot};
use crate::stopper::Stopper;

/// На столько вырастает цель занятия памяти, когда предел достигнут, а процесс ещё жив.
const INFLATION_STEP: u64 = 256 * 1024 * 1024;

/// Состояние инстанса в жизненном цикле.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Собран, ещё не запущен.
    Built,
    /// Поднимаются слушатели и запускаются модули.
    Starting,
    /// Работает: слушатели принимают соединения, модули запущены.
    Running,
    /// Останавливается.
    Stopping,
    /// Остановлен.
    Stopped,
    /// Не запустился.
    Failed,
}

/// Модуль, чьё состояние читает инстанс: имя и его здоровье, если модуль его завёл.
type Observed = (&'static str, Option<Health>);

/// Инстанс службы. Собирает модули, поднимает слушатели и владеет жизненным циклом.
///
/// Порядок задан сборкой: модули запускаются в порядке объявления, останавливаются в обратном.
/// Инстанс можно запустить один раз. Остановка доводится до конца при любой ошибке модуля.
pub struct Instance {
    entries: Vec<Entry>,
    observed: Arc<[Observed]>,
    config: BootstrapConfig,
    token: CancellationToken,
    halt: Halt,
    state: Arc<Mutex<State>>,
    listener: Option<Listener>,
}

fn module_phase(health: Option<&Health>) -> Phase {
    health.map_or(Phase::Serving, |health| health.snapshot().phase())
}

fn snapshot_of(state: State, observed: &[Observed]) -> Snapshot {
    let modules: Vec<ModuleSnapshot> = observed
        .iter()
        .map(|(name, health)| ModuleSnapshot::new(name, module_phase(health.as_ref())))
        .collect();
    let readiness = if state == State::Running {
        Phase::worst(modules.iter().map(ModuleSnapshot::phase))
    } else {
        Phase::NotServing
    };
    let liveness = if modules.iter().any(|module| module.phase() == Phase::Failed) {
        Phase::Failed
    } else {
        Phase::Serving
    };
    Snapshot::new(readiness, liveness, modules)
}

/// Выполняет точку модуля в отдельной задаче: паника в одной точке не сорвёт остановку остальных.
async fn isolated<T, F>(point: F) -> Result<T, Panic>
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    match tokio::spawn(point).await {
        Ok(value) => Ok(value),
        Err(join) if join.is_panic() => Err(Panic::from_payload(join.try_into_panic().ok())),
        Err(_) => Err(Panic(None)),
    }
}

fn lock<T>(state: &Mutex<T>) -> T
where
    T: Copy,
{
    *state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Instance {
    pub(crate) fn new(
        entries: Vec<Entry>,
        config: BootstrapConfig,
        token: CancellationToken,
        halt: Halt,
    ) -> Self {
        let observed: Vec<Observed> = entries
            .iter()
            .map(|entry| (entry.name, entry.health.clone()))
            .collect();
        Self {
            entries,
            observed: observed.into(),
            config,
            token,
            halt,
            state: Arc::new(Mutex::new(State::Built)),
            listener: None,
        }
    }

    /// Состояние в жизненном цикле.
    pub fn state(&self) -> State {
        lock(&self.state)
    }

    /// Состояние на момент чтения: readiness, liveness и фазы модулей.
    pub fn snapshot(&self) -> Snapshot {
        snapshot_of(self.state(), &self.observed)
    }

    /// Адрес REST-слушателя, если он запущен.
    pub fn address(&self) -> Option<SocketAddr> {
        self.listener.as_ref().map(Listener::address)
    }

    /// Остановщик: требует остановки с пояснением, пока инстанс работает в другой задаче.
    pub fn stopper(&self) -> Stopper {
        Stopper::new(self.halt.clone())
    }

    /// Дескриптор апоптоза: отчёт о нехватке памяти для учений и для границы запроса.
    pub fn apoptosis(&self) -> Apoptosis {
        Apoptosis::new(self.config.control().oom().is_some(), self.halt.clone())
    }

    /// Запустить: поднять слушатели, затем запустить модули в порядке сборки. Ошибка запуска
    /// останавливает уже созданное в обратном порядке. Повторный запуск — ошибка.
    pub async fn start(&mut self) -> Result<(), Error> {
        if self.state() != State::Built {
            return Err(Error::State {
                action: "be started",
            });
        }
        self.set_state(State::Starting);
        if let Some(rest) = self.config.rest() {
            let listener =
                Listener::bind(rest, self.source())
                    .await
                    .map_err(|source| Error::Bind {
                        address: format!("{}:{}", rest.host(), rest.port()),
                        source,
                    });
            match listener {
                Ok(listener) => self.listener = Some(listener),
                Err(error) => {
                    tracing::error!(error = %error, "the instance failed to start");
                    self.release().await;
                    self.set_state(State::Failed);
                    return Err(error);
                }
            }
        }
        for index in 0..self.entries.len() {
            let name = self.entries[index].name;
            let module = Arc::clone(&self.entries[index].module);
            let outcome = isolated(module.start()).await;
            let failure = match outcome {
                Ok(Ok(())) => {
                    tracing::info!(module = name, "module started");
                    continue;
                }
                Ok(Err(source)) => {
                    tracing::error!(module = name, error = %source, "module failed to start");
                    source
                }
                Err(panic) => {
                    tracing::error!(module = name, error = %panic, "module failed to start");
                    Box::new(panic) as crate::ModuleError
                }
            };
            self.release().await;
            self.set_state(State::Failed);
            return Err(Error::Start {
                module: name,
                source: failure,
            });
        }
        self.set_state(State::Running);
        tracing::info!(modules = self.entries.len(), "the instance is running");
        Ok(())
    }

    /// Остановить. Readiness сразу уходит вниз. Затем идёт дренаж всех модулей под общим
    /// таймаутом, отменяются токены модулей, и модули останавливаются в обратном порядке.
    /// Повторный вызов ничего не делает.
    pub async fn stop(&mut self) {
        if matches!(self.state(), State::Stopping | State::Stopped) {
            return;
        }
        let running = self.state() == State::Running;
        self.set_state(State::Stopping);
        if running {
            self.drain().await;
        }
        self.release().await;
        self.set_state(State::Stopped);
        tracing::info!("the instance is stopped");
    }

    /// Работать до сигнала завершения или требования остановки. Код выхода: 0 — остановка,
    /// 1 — ошибка запуска, 130 — повторный сигнал, 137 — апоптоз без предела памяти контейнера.
    pub async fn run(mut self) -> ExitCode {
        if let Err(error) = self.start().await {
            tracing::error!(error = %error, "the instance failed to start");
            return ExitCode::from(1);
        }
        self.listen_to_signals();
        match self.halt.wait().await {
            Stop::Apoptosis(reason) => self.apoptose(reason).await,
            Stop::Signal | Stop::Request(_) => {
                self.stop().await;
                ExitCode::SUCCESS
            }
        }
    }

    fn set_state(&self, state: State) {
        *self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = state;
    }

    fn source(&self) -> SnapshotSource {
        let state = Arc::clone(&self.state);
        let observed = Arc::clone(&self.observed);
        Arc::new(move || snapshot_of(lock(&state), &observed))
    }

    fn listen_to_signals(&self) {
        let halt = self.halt.clone();
        tokio::spawn(async move {
            if let Err(error) = signals::terminate().await {
                tracing::error!(
                    error = %error,
                    "termination signals are not being listened to; the instance can be stopped \
                     only by a request"
                );
                return;
            }
            if halt.stop(Stop::Signal) {
                tracing::info!(
                    "termination signal received: the instance is stopping. A repeated signal \
                     exits the process immediately"
                );
                let _ = signals::terminate().await;
            }
            std::process::exit(130);
        });
    }

    /// Дренаж всех модулей параллельно под общим таймаутом. Ошибка, паника и истечение таймаута
    /// попадают в журнал и остановку не прерывают.
    async fn drain(&self) {
        let timeout = self.config.control().drain_timeout();
        let mut tasks: Vec<(&'static str, JoinHandle<()>)> = Vec::new();
        for entry in &self.entries {
            let module = Arc::clone(&entry.module);
            let name = entry.name;
            tasks.push((
                name,
                tokio::spawn(async move {
                    match tokio::time::timeout(timeout, module.drain()).await {
                        Ok(Ok(())) => {}
                        Ok(Err(source)) => {
                            tracing::warn!(module = name, error = %source, "module failed to drain")
                        }
                        Err(_) => tracing::warn!(
                            module = name,
                            timeout = ?timeout,
                            "module did not finish draining within the drain timeout"
                        ),
                    }
                }),
            ));
        }
        for (name, task) in tasks {
            if task.await.is_err() {
                tracing::error!(module = name, "module panicked while draining");
            }
        }
    }

    /// Останавливает модули в обратном порядке сборки. С таймаутом не остановившиеся модули
    /// остаются как есть — об этом пишется в журнал.
    async fn stop_modules(&self, timeout: Option<Duration>) {
        let stopping = async {
            for entry in self.entries.iter().rev() {
                let module = Arc::clone(&entry.module);
                let name = entry.name;
                match isolated(module.stop()).await {
                    Ok(Ok(())) => {}
                    Ok(Err(source)) => {
                        tracing::error!(module = name, error = %source, "module failed to stop")
                    }
                    Err(panic) => {
                        tracing::error!(module = name, error = %panic, "module failed to stop")
                    }
                }
            }
        };
        match timeout {
            None => stopping.await,
            Some(limit) => {
                if tokio::time::timeout(limit, stopping).await.is_err() {
                    tracing::warn!(
                        limit = ?limit,
                        "modules did not stop within the timeout; proceeding without them"
                    );
                }
            }
        }
    }

    /// Отменяет токены модулей, останавливает модули, останавливает наблюдение за зависимостями
    /// и слушатель. Ошибка или паника одного модуля не мешает остальным.
    async fn release(&mut self) {
        self.token.cancel();
        self.stop_modules(None).await;
        for entry in &mut self.entries {
            entry.dependencies.shutdown().await;
        }
        if let Some(listener) = self.listener.take() {
            listener.shutdown().await;
        }
    }

    /// Апоптоз: readiness уходит вниз, liveness не меняется — перезапуск должна вызвать не проба,
    /// а ядро. Модули останавливаются, затем процесс занимает память до предела контейнера.
    async fn apoptose(&mut self, reason: String) -> ExitCode {
        tracing::error!(
            reason,
            memory = memory::resident_bytes(),
            "apoptosis: the service cannot recover from the memory shortage and will be unloaded"
        );
        self.set_state(State::Stopping);
        let timeout = self
            .config
            .control()
            .oom()
            .map(|oom| oom.modules_shutdown_timeout());
        self.token.cancel();
        self.stop_modules(timeout).await;
        for entry in &mut self.entries {
            entry.dependencies.shutdown().await;
        }
        let Some(limit) = memory::container_limit() else {
            tracing::error!("the container has no memory limit; the process exits with code 137");
            return ExitCode::from(137);
        };
        let mut target = limit;
        loop {
            match memory::inflate(target).await {
                Ok(()) => target = target.saturating_add(INFLATION_STEP),
                Err(error) => {
                    tracing::error!(
                        %error,
                        "memory inflation stopped before the limit; the process exits with code 137"
                    );
                    return ExitCode::from(137);
                }
            }
        }
    }
}
