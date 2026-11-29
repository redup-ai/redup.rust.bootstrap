//! Инстанс службы: модули, слушатели и жизненный цикл.

use std::future::Future;
use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::apoptosis::Apoptosis;
use crate::bootstrap_config::BootstrapConfig;
use crate::builder::Assembled;
use crate::dependency::Dependencies;
use crate::error::Error;
use crate::halt::{Halt, Stop};
use crate::info_source::InfoSource;
use crate::listener::{Listener, Routes};
use crate::memory;
use crate::panic_error::Panic;
use crate::signals;
use crate::stopper::Stopper;
use crate::telemetry::Telemetry;
use crate::telemetry::journal::{Logging, fatal};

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

/// Инстанс службы. Собирает модули, поднимает слушатели и владеет жизненным циклом.
///
/// Порядок задан сборкой: модули запускаются в порядке объявления, останавливаются в обратном.
/// Инстанс можно запустить один раз. Остановка доводится до конца при любой ошибке модуля.
pub struct Instance {
    info: Arc<InfoSource>,
    dependencies: Vec<Dependencies>,
    config: BootstrapConfig,
    telemetry: Arc<Telemetry>,
    token: CancellationToken,
    halt: Halt,
    listener: Option<Listener>,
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

impl Instance {
    pub(crate) fn new(assembled: Assembled) -> Self {
        let Assembled {
            entries,
            dependencies,
            configs,
            telemetry,
            config,
            service,
            token,
            halt,
        } = assembled;
        let handles = dependencies.iter().map(Dependencies::handles).collect();
        let info = Arc::new(InfoSource::new(
            service,
            entries,
            handles,
            configs,
            telemetry.load(),
        ));
        Self {
            info,
            dependencies,
            config,
            telemetry: Arc::new(telemetry),
            token,
            halt,
            listener: None,
        }
    }

    /// Состояние в жизненном цикле.
    pub fn state(&self) -> State {
        self.info.state()
    }

    /// Состояние на момент чтения: readiness, liveness и фазы модулей.
    pub fn snapshot(&self) -> crate::snapshot::Snapshot {
        self.info.snapshot()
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

    /// Ручка управления журналом: уровень, формат и захват сообщений.
    pub fn logging(&self) -> Logging {
        self.telemetry.logging()
    }

    /// Запустить: поднять слушатели, затем запустить модули в порядке сборки. Ошибка запуска
    /// останавливает уже созданное в обратном порядке. Повторный запуск — ошибка.
    pub async fn start(&mut self) -> Result<(), Error> {
        if self.state() != State::Built {
            return Err(Error::State {
                action: "be started",
            });
        }
        self.info.set_state(State::Starting);
        self.info.mark_started();
        self.start_load_average();
        if let Some(rest) = self.config.rest() {
            let routes = Routes {
                snapshot: self.snapshot_source(),
                telemetry: Arc::clone(&self.telemetry),
                info: Arc::clone(&self.info),
            };
            let listener = Listener::bind(rest, routes)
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
                    self.info.set_state(State::Failed);
                    return Err(error);
                }
            }
        }
        let entries: Vec<(std::sync::Arc<dyn crate::runtime::Runtime>, &'static str)> = self
            .info
            .modules()
            .iter()
            .map(|entry| (Arc::clone(&entry.module), entry.name))
            .collect();
        for (module, name) in entries {
            match isolated(module.start()).await {
                Ok(Ok(())) => {
                    tracing::info!(module = name, "module started");
                }
                Ok(Err(source)) => {
                    tracing::error!(module = name, error = %source, "module failed to start");
                    self.release().await;
                    self.info.set_state(State::Failed);
                    return Err(Error::Start {
                        module: name,
                        source,
                    });
                }
                Err(panic) => {
                    // Сама паника уже записана перехватчиком с местом и стеком.
                    tracing::warn!(
                        module = name,
                        error = %panic,
                        "module failed to start after a panic recorded above"
                    );
                    self.release().await;
                    self.info.set_state(State::Failed);
                    return Err(Error::Start {
                        module: name,
                        source: Box::new(panic),
                    });
                }
            }
        }
        self.info.set_state(State::Running);
        tracing::info!(
            service = self.info.service().name(),
            version = self.info.service().version(),
            modules = self.info.modules().len(),
            "the instance is running"
        );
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
        self.info.set_state(State::Stopping);
        if running {
            self.drain().await;
        }
        self.finish().await;
    }

    /// Фатальная остановка: дренаж не выполняется, чтобы не продолжать работу, которая может
    /// повредить данные. Токены отменяются, модули останавливаются в обратном порядке.
    async fn stop_fatal(&mut self) {
        if matches!(self.state(), State::Stopping | State::Stopped) {
            return;
        }
        self.info.set_state(State::Stopping);
        self.finish().await;
    }

    /// Общая часть остановки: отмена токенов, остановка модулей, слушателя и запись об остановке.
    async fn finish(&mut self) {
        self.release().await;
        self.info.set_state(State::Stopped);
        tracing::info!("the instance is stopped");
        #[cfg(feature = "otlp")]
        self.telemetry.finish();
    }

    /// Работать до сигнала завершения или требования остановки. Код выхода: 0 — штатная
    /// остановка, 1 — ошибка запуска или фатальный отчёт, 130 — повторный сигнал, 137 — апоптоз
    /// без предела памяти контейнера.
    pub async fn run(mut self) -> ExitCode {
        if let Err(error) = self.start().await {
            tracing::error!(error = %error, "the instance failed to start");
            return ExitCode::from(1);
        }
        self.listen_to_signals();
        match self.halt.wait().await {
            Stop::Fatal(reason) => {
                fatal!(
                    reason = reason.as_str(),
                    "the service stops on a fatal report: continuing may corrupt data"
                );
                self.stop_fatal().await;
                ExitCode::from(1)
            }
            Stop::Apoptosis(reason) => self.apoptose(reason).await,
            Stop::Signal | Stop::Request(_) => {
                self.stop().await;
                ExitCode::SUCCESS
            }
        }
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

    /// Пересчёт скользящих средних нагрузки — до остановки инстанса.
    fn start_load_average(&self) {
        let token = self.token.child_token();
        let averages = self.telemetry.clone();
        tokio::spawn(async move {
            averages.run(token).await;
        });
    }

    /// Источник снимка состояния для проб.
    fn snapshot_source(&self) -> crate::listener::SnapshotSource {
        let info = Arc::clone(&self.info);
        Arc::new(move || info.snapshot())
    }

    /// Дренаж всех модулей параллельно под общим таймаутом. Ошибка, паника и истечение таймаута
    /// попадают в журнал и остановку не прерывают.
    async fn drain(&self) {
        let timeout = self.config.control().drain_timeout();
        let mut tasks: Vec<(&'static str, JoinHandle<()>)> = Vec::new();
        for entry in self.info.modules() {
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
                tracing::warn!(module = name, "module panicked while draining");
            }
        }
    }

    /// Останавливает модули в обратном порядке сборки. С таймаутом не остановившиеся модули
    /// остаются как есть — об этом пишется в журнал.
    async fn stop_modules(&self, timeout: Option<Duration>) {
        let stopping = async {
            for entry in self.info.modules().iter().rev() {
                let module = Arc::clone(&entry.module);
                let name = entry.name;
                match isolated(module.stop()).await {
                    Ok(Ok(())) => {}
                    Ok(Err(source)) => {
                        tracing::error!(module = name, error = %source, "module failed to stop")
                    }
                    Err(panic) => {
                        tracing::warn!(
                            module = name,
                            error = %panic,
                            "module failed to stop after a panic recorded above"
                        );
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
        for dependencies in &mut self.dependencies {
            dependencies.shutdown().await;
        }
        if let Some(listener) = self.listener.take() {
            listener.shutdown().await;
        }
    }

    /// Апоптоз: readiness уходит вниз, liveness не меняется — перезапуск должна вызвать не проба,
    /// а ядро. Модули останавливаются, затем процесс занимает память до предела контейнера.
    async fn apoptose(&mut self, reason: String) -> ExitCode {
        fatal!(
            reason,
            memory = memory::resident_bytes(),
            limit = memory::container_limit(),
            "apoptosis: the service cannot recover from the memory shortage and will be unloaded"
        );
        self.info.set_state(State::Stopping);
        let timeout = self
            .config
            .control()
            .oom()
            .map(|oom| oom.modules_shutdown_timeout());
        self.token.cancel();
        self.stop_modules(timeout).await;
        for dependencies in &mut self.dependencies {
            dependencies.shutdown().await;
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
