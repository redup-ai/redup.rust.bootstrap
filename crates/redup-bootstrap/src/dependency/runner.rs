//! Фоновый цикл состояния зависимости: автомат `Pending → Initializing → Up ⇄ Down` поверх зонда
//! и опциональной инициализации.

use std::sync::{Arc, Mutex};

use redup_abstractions::{
    DependencyActivity, DependencyInfo, DependencyState, Observation, Probe, ProbeSettings,
};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::dependency::init::Init;
use crate::dependency::watch_settings::WatchSettings;
use crate::init_policy::InitPolicy;
use crate::watch_mode::WatchMode;

/// Текст отказа зонда: задача зонда закончилась без отмены своего токена.
const PROBE_STOPPED: &str = "probe stopped unexpectedly";

/// Текст истечения предела одноразовой пробы режима `Once`.
const TRIAL_TIMEOUT: &str = "probe trial did not finish within the timeout";

/// Зонд и его окружение: задача, токен, канал наблюдений и признак потреблённого дескриптора.
struct ProbeTask {
    handle: JoinHandle<()>,
    token: CancellationToken,
    observations: watch::Receiver<Observation>,
    sender: watch::Sender<Observation>,
    /// Дескриптор задачи уже потреблён (`select!` довёл его до готовности); повторный `await`
    /// по такому дескриптору запрещён.
    handle_done: bool,
}

/// Чем закончилось ожидание доступности или недоступности соседа.
enum Wait {
    /// Условие достигнуто.
    Reached,
    /// Цикл отменён.
    Cancelled,
    /// Зонд закончился без отмены своего токена: отказ зонда.
    ProbeLost,
}

/// Чем закончился запуск инициализации.
enum InitRun {
    /// Инициализация выполнена успешно.
    Done,
    /// Цикл отменён.
    Cancelled,
    /// Зонд сообщил о недоступности: вернуться к ожиданию доступности соседа.
    ProbeLost,
}

/// Стартовые данные цикла зависимости, собираемые при регистрации.
pub(crate) struct RunnerStart {
    /// Модуль, который зарегистрировал зависимость.
    pub module: &'static str,
    /// Имя зависимости.
    pub name: String,
    /// Зонд, если задан.
    pub probe: Option<Arc<dyn Probe>>,
    /// Инициализация, если задана.
    pub init: Option<Init>,
    /// Действующий режим наблюдения.
    pub mode: WatchMode,
    /// Настройки наблюдения модуля.
    pub settings: WatchSettings,
    /// Канал сведений о зависимости.
    pub info: watch::Sender<DependencyInfo>,
    /// Чтение канала сведений для сравнения при публикации.
    pub changes: watch::Receiver<DependencyInfo>,
    /// Токен остановки цикла.
    pub token: CancellationToken,
}

/// Цикл состояния одной зависимости.
pub(crate) struct Runner {
    start: RunnerStart,
    activity: DependencyActivity,
    ever_up: bool,
    init_done: bool,
    probe_task: Option<ProbeTask>,
}

impl Runner {
    /// Цикл для зависимости, зарегистрированной в модуле с действующим режимом `mode`.
    pub(crate) fn new(start: RunnerStart) -> Self {
        let activity = if start.mode == WatchMode::Placebo {
            DependencyActivity::Placebo
        } else {
            DependencyActivity::Active
        };
        Self {
            start,
            activity,
            ever_up: false,
            init_done: false,
            probe_task: None,
        }
    }

    /// Влияет ли зависимость на фазу модуля с ролью `Critical`: в режиме `Full` — всегда, в
    /// остальных режимах — до первого `Up`.
    fn gating(&self) -> bool {
        self.start.mode == WatchMode::Full || !self.ever_up
    }

    /// Опубликовать состояние, сохранив последнюю ошибку.
    fn set_state(&mut self, state: DependencyState) {
        let last_error = self.start.changes.borrow().last_error().map(str::to_owned);
        self.emit(state, last_error);
    }

    /// Опубликовать состояние с новой последней ошибкой.
    fn set_state_with_error(&mut self, state: DependencyState, last_error: Option<String>) {
        self.emit(state, last_error);
    }

    /// Стереть последнюю ошибку, оставив состояние прежним.
    fn clear_error(&mut self) {
        let state = self.start.changes.borrow().state();
        self.emit(state, None);
    }

    /// Переопубликовать текущее состояние (после смены активности или влияния на старт).
    fn republish(&mut self) {
        let last_error = self.start.changes.borrow().last_error().map(str::to_owned);
        let state = self.start.changes.borrow().state();
        self.emit(state, last_error);
    }

    /// Записать новое состояние в канал и записать в журнал смену состояния.
    fn emit(&mut self, state: DependencyState, last_error: Option<String>) {
        let next = DependencyInfo::new(state, self.activity, self.gating(), last_error);
        {
            let current = self.start.changes.borrow();
            if *current == next {
                return;
            }
            if current.state() != next.state() {
                let (module, name, value) =
                    (self.start.module, self.start.name.as_str(), next.state());
                if next.state() == DependencyState::Down {
                    tracing::warn!(module = module, dependency = name, state = %value, "dependency changed state");
                } else {
                    tracing::info!(module = module, dependency = name, state = %value, "dependency changed state");
                }
            }
        }
        self.start.info.send_replace(next);
    }

    /// Запустить зонд отдельной фоновой задачей, если он есть и не заглушен режимом.
    fn start_probe(&mut self) {
        let Some(probe) = self.start.probe.take() else {
            return;
        };
        if self.start.mode == WatchMode::Placebo || self.start.mode == WatchMode::Once {
            // Зонд заглушен режимом и отбрасывается; в режиме `Once` пробой управляет отдельная
            // задача. Держим зонд в поле до конца запуска, чтобы не потерять.
            self.start.probe = Some(probe);
            return;
        }
        let settings = ProbeSettings::new(
            self.start.settings.pull_delay(),
            self.start.settings.timeout(),
        );
        let (sender, observations) = watch::channel(Observation::unknown());
        let task_token = self.start.token.child_token();
        let probe_token = task_token.clone();
        let task_sender = sender.clone();
        let handle = tokio::spawn(async move {
            probe.run(&settings, task_sender, probe_token).await;
        });
        self.probe_task = Some(ProbeTask {
            handle,
            token: task_token,
            observations,
            sender,
            handle_done: false,
        });
    }

    /// Остановить зонд: отменить его токен и дождаться задачи.
    async fn stop_probe(&mut self) {
        let Some(mut task) = self.probe_task.take() else {
            return;
        };
        task.token.cancel();
        if !task.handle_done {
            let _ = (&mut task.handle).await;
        }
    }

    /// Ждать доступности соседа. После пробуждения смотрится последнее значение канала, а не
    /// событие: устаревшее ожидание не мешает следующим изменениям.
    async fn wait_available(&mut self) -> Wait {
        let Some(task) = self.probe_task.as_mut() else {
            return Wait::Reached;
        };
        loop {
            if task.observations.borrow().is_available() {
                return Wait::Reached;
            }
            tokio::select! {
                biased;
                _ = self.start.token.cancelled() => return Wait::Cancelled,
                changed = task.observations.changed() => {
                    let _ = changed;
                    if task.observations.borrow().is_available() {
                        return Wait::Reached;
                    }
                }
                _ = &mut task.handle => {
                    task.handle_done = true;
                    if task.token.is_cancelled() {
                        return Wait::Cancelled;
                    }
                    tracing::error!(
                        module = self.start.module,
                        dependency = self.start.name.as_str(),
                        error = PROBE_STOPPED,
                        "dependency probe finished without cancellation",
                    );
                    return Wait::ProbeLost;
                }
            }
        }
    }

    /// Ждать недоступности соседа.
    async fn wait_unavailable(&mut self) -> Wait {
        let Some(task) = self.probe_task.as_mut() else {
            return Wait::Reached;
        };
        loop {
            if !task.observations.borrow().is_available() {
                return Wait::Reached;
            }
            tokio::select! {
                biased;
                _ = self.start.token.cancelled() => return Wait::Cancelled,
                changed = task.observations.changed() => {
                    let _ = changed;
                    if !task.observations.borrow().is_available() {
                        return Wait::Reached;
                    }
                }
                _ = &mut task.handle => {
                    task.handle_done = true;
                    if task.token.is_cancelled() {
                        return Wait::Cancelled;
                    }
                    tracing::error!(
                        module = self.start.module,
                        dependency = self.start.name.as_str(),
                        error = PROBE_STOPPED,
                        "dependency probe finished without cancellation",
                    );
                    return Wait::ProbeLost;
                }
            }
        }
    }

    /// Выполнить инициализацию с повторами через паузу. В `check_probe` передаётся, следует ли
    /// между повторами проверять доступность соседа (в режиме `Once` зонд не действует).
    async fn run_init(&mut self, init: &Init, check_probe: bool) -> InitRun {
        loop {
            let result = tokio::select! {
                biased;
                _ = self.start.token.cancelled() => return InitRun::Cancelled,
                result = init.execute() => result,
            };
            match result {
                Ok(()) => {
                    self.clear_error();
                    tracing::info!(
                        module = self.start.module,
                        dependency = self.start.name.as_str(),
                        "dependency initialized",
                    );
                    return InitRun::Done;
                }
                Err(error) => {
                    let text = error.to_string();
                    tracing::error!(
                        module = self.start.module,
                        dependency = self.start.name.as_str(),
                        error = text.as_str(),
                        "dependency initialization failed; retry scheduled",
                    );
                    let state = self.start.changes.borrow().state();
                    self.set_state_with_error(state, Some(text));
                    tokio::select! {
                        biased;
                        _ = self.start.token.cancelled() => return InitRun::Cancelled,
                        _ = tokio::time::sleep(self.start.settings.pull_delay()) => {}
                    }
                    let probe_unavailable = check_probe
                        && self
                            .probe_task
                            .as_ref()
                            .is_some_and(|task| !task.observations.borrow().is_available());
                    if probe_unavailable {
                        // Зонд сообщил о недоступности — вернуться к ожиданию доступности.
                        return InitRun::ProbeLost;
                    }
                }
            }
        }
    }

    /// Отметить отказ зонда: недоступность в канале наблюдений и состояние `Down`.
    fn mark_probe_lost(&mut self) {
        if let Some(task) = self.probe_task.as_ref() {
            task.sender.send_replace(Observation::down(PROBE_STOPPED));
        }
        self.set_state_with_error(DependencyState::Down, Some(PROBE_STOPPED.to_owned()));
    }

    /// Запуск цикла: режимы `Full`, `Startup`, `StartupThenObserve`, `Placebo` и зависимости без
    /// зонда.
    async fn run_loop(&mut self) {
        let init = self.start.init.take();
        loop {
            // Ожидание достижимости зависимости (у чистой инициализации и placebo зонда нет).
            if self.probe_task.is_some() {
                match self.wait_available().await {
                    Wait::Reached => {}
                    Wait::Cancelled => return,
                    Wait::ProbeLost => {
                        self.mark_probe_lost();
                        return;
                    }
                }
            }

            // Инициализация: до первого успеха; при `OnEachReconnect` — на каждом восстановлении.
            let pending_init = init
                .as_ref()
                .filter(|init| !self.init_done || init.policy() == InitPolicy::OnEachReconnect);
            if let Some(init) = pending_init {
                self.set_state(DependencyState::Initializing);
                match self.run_init(init, self.probe_task.is_some()).await {
                    InitRun::Done => self.init_done = true,
                    InitRun::Cancelled => return,
                    InitRun::ProbeLost => {
                        // Зонд умер во время повторов инициализации — вернуться к ожиданию.
                        let state = if self.ever_up {
                            DependencyState::Down
                        } else {
                            DependencyState::Pending
                        };
                        self.set_state(state);
                        continue;
                    }
                }
            }

            self.ever_up = true;
            self.set_state_with_error(DependencyState::Up, None);

            if self.probe_task.is_none() {
                // Наблюдать нечего: чистая инициализация завершена либо зонд заглушен placebo.
                if self.activity == DependencyActivity::Active {
                    self.activity = DependencyActivity::Completed;
                    self.republish();
                    tracing::info!(
                        module = self.start.module,
                        dependency = self.start.name.as_str(),
                        "dependency completed: init done, nothing to watch",
                    );
                }
                return;
            }

            if self.start.mode == WatchMode::Startup {
                // Режим `Startup`: зонд выполнил свою задачу (удерживал старт до успеха) — останавливаем и
                // освобождаем его, чтобы не держать ни трафик опросов, ни соединения.
                self.activity = DependencyActivity::Completed;
                self.republish();
                tracing::info!(
                    module = self.start.module,
                    dependency = self.start.name.as_str(),
                    "dependency completed: startup probe succeeded, watching stopped",
                );
                return;
            }

            match self.wait_unavailable().await {
                Wait::Reached => {
                    let error = self
                        .probe_task
                        .as_ref()
                        .and_then(|task| task.observations.borrow().error().map(str::to_owned));
                    self.set_state_with_error(DependencyState::Down, error);
                }
                Wait::Cancelled => return,
                Wait::ProbeLost => {
                    self.mark_probe_lost();
                    return;
                }
            }
        }
    }

    /// Запуск режима `Once`: инициализация до успеха, она удерживает старт; состояние `Up` не ждёт пробу.
    async fn run_once(&mut self, shot: Option<JoinHandle<()>>, report: &Mutex<Option<String>>) {
        let init = self.start.init.take();
        if let Some(init) = init.as_ref() {
            // Политика `OnEachReconnect` в режиме `Once` ведёт себя как `Once`.
            if !self.init_done {
                self.set_state(DependencyState::Initializing);
                match self.run_init(init, false).await {
                    InitRun::Done => self.init_done = true,
                    InitRun::Cancelled | InitRun::ProbeLost => return,
                }
            }
        }
        self.ever_up = true;
        self.activity = DependencyActivity::Completed;
        let recorded = report
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        self.set_state_with_error(DependencyState::Up, recorded);
        tracing::info!(
            module = self.start.module,
            dependency = self.start.name.as_str(),
            "dependency completed: initialization done, nothing to watch",
        );
        // Ждём одноразовую пробу, чтобы канал сведений о зависимости жил, пока она пишет.
        if let Some(shot) = shot {
            let _ = shot.await;
        }
    }

    /// Жизненный цикл зависимости целиком.
    pub(crate) async fn run(mut self) {
        // Одноразовая проба режима `Once` выполняется параллельно с инициализацией и не
        // задерживает наступление `Up`.
        let report = Arc::new(Mutex::new(None::<String>));
        let mut shot = None;
        match self.start.mode {
            WatchMode::Once => {
                if let Some(probe) = self.start.probe.take() {
                    shot = Some(spawn_shot(
                        probe,
                        &self.start.settings,
                        self.start.info.clone(),
                        self.start.token.child_token(),
                        Arc::clone(&report),
                        self.start.module,
                        self.start.name.clone(),
                    ));
                }
            }
            WatchMode::Placebo => self.start.probe = None,
            _ => self.start_probe(),
        }
        if self.start.mode == WatchMode::Once {
            self.run_once(shot, report.as_ref()).await;
        } else {
            self.run_loop().await;
            self.stop_probe().await;
        }
    }
}

/// Итог одноразовой пробы режима `Once`.
enum ShotOutcome {
    /// Цикл отменён, проба остановлена.
    Cancelled,
    /// Зонд сообщил наблюдение.
    Observed(Observation),
    /// Предел длительности пробы истёк.
    Timeout,
}

/// Сообщить об отказе одноразовой пробы: в общий снимок для цикла и в сведения о зависимости.
fn record_trial_failure(
    report: &Mutex<Option<String>>,
    info: &watch::Sender<DependencyInfo>,
    text: String,
) {
    *report
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(text.clone());
    info.send_if_modified(|current| {
        if current.last_error() == Some(text.as_str()) {
            return false;
        }
        *current = DependencyInfo::new(
            current.state(),
            current.activity(),
            current.gating(),
            Some(text.clone()),
        );
        true
    });
}

/// Первое наблюдение зонда, отличное от «ещё не проверялся».
async fn first_observation(observations: &mut watch::Receiver<Observation>) -> Observation {
    loop {
        let current = observations.borrow().clone();
        if current != Observation::unknown() {
            return current;
        }
        if observations.changed().await.is_err() {
            // Зонд закончился, ничего не сообщив: отказ — берём последнее наблюдение.
            return observations.borrow().clone();
        }
    }
}

/// Одноразовая проба режима `Once`: зонд выполняется параллельно один раз с пределом `timeout`
/// на всю пробу; результат идёт в журнал и в последнюю ошибку сведения о зависимости, но ни на
/// состояние, ни на влияние на старт, не влияет. После пробы зонд останавливается.
fn spawn_shot(
    probe: Arc<dyn Probe>,
    settings: &WatchSettings,
    info: watch::Sender<DependencyInfo>,
    token: CancellationToken,
    report: Arc<Mutex<Option<String>>>,
    module: &'static str,
    name: String,
) -> JoinHandle<()> {
    let probe_settings = ProbeSettings::new(settings.pull_delay(), settings.timeout());
    let limit = settings.timeout();
    tokio::spawn(async move {
        let (observations_tx, mut observations_rx) = watch::channel(Observation::unknown());
        let probe_token = token.child_token();
        let task_token = probe_token.clone();
        let task = tokio::spawn(async move {
            probe
                .run(&probe_settings, observations_tx, task_token)
                .await;
        });
        let outcome = tokio::select! {
            biased;
            _ = token.cancelled() => ShotOutcome::Cancelled,
            _ = tokio::time::sleep(limit) => ShotOutcome::Timeout,
            observation = first_observation(&mut observations_rx) => ShotOutcome::Observed(observation),
        };
        // После пробы зонд останавливается: ни опросов, ни соединений не остаётся.
        probe_token.cancel();
        let _ = task.await;
        match outcome {
            ShotOutcome::Cancelled => {}
            ShotOutcome::Observed(observation) if observation.is_available() => {
                tracing::info!(
                    module = module,
                    dependency = name.as_str(),
                    "dependency probe trial succeeded",
                );
            }
            ShotOutcome::Observed(observation) => {
                let text = observation
                    .error()
                    .map_or_else(|| "probe trial failed".to_owned(), str::to_owned);
                tracing::warn!(
                    module = module,
                    dependency = name.as_str(),
                    error = text.as_str(),
                    "dependency probe trial failed",
                );
                record_trial_failure(&report, &info, text);
            }
            ShotOutcome::Timeout => {
                tracing::warn!(
                    module = module,
                    dependency = name.as_str(),
                    error = TRIAL_TIMEOUT,
                    "dependency probe trial failed",
                );
                record_trial_failure(&report, &info, TRIAL_TIMEOUT.to_owned());
            }
        }
    })
}

/// Супервизор цикла: если задача цикла погибла по панике, состояние переводится в `Down` с
/// текстом ошибки, а не остаётся застывшим.
pub(crate) fn spawn_supervisor(
    inner: JoinHandle<()>,
    info: watch::Sender<DependencyInfo>,
    module: &'static str,
    name: String,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let outcome = inner.await;
        let Err(error) = outcome else {
            return;
        };
        if !error.is_panic() {
            return;
        }
        let text = panic_text(error);
        tracing::error!(
            module = module,
            dependency = name.as_str(),
            error = text.as_str(),
            "dependency loop panicked; watching stopped",
        );
        info.send_if_modified(|current| {
            if current.state() == DependencyState::Down
                && current.last_error() == Some(text.as_str())
            {
                return false;
            }
            *current = DependencyInfo::new(
                DependencyState::Down,
                current.activity(),
                current.gating(),
                Some(text.clone()),
            );
            true
        });
    })
}

/// Текст паники из дескриптора задачи, если он распознан.
fn panic_text(error: tokio::task::JoinError) -> String {
    let payload = error.into_panic();
    if let Some(text) = payload.downcast_ref::<&'static str>() {
        return (*text).to_owned();
    }
    if let Some(text) = payload.downcast_ref::<String>() {
        return text.clone();
    }
    "dependency loop panicked".to_owned()
}
