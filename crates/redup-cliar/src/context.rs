//! Контекст выполнения команды: отмена, вывод, журнал, терминал и каталог команд.

use std::future::Future;
use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use crate::app_meta::AppMeta;
use crate::command_info::CommandInfo;
use crate::error::{Error, Result};
use crate::logging::LogHandle;
use crate::output::Output;
use crate::registry::Registry;
use crate::terminal::Terminal;

/// Контекст выполнения команды.
///
/// Клонирование разделяет приёмник вывода и терминал; токен отмены и каталог тоже общие.
/// Команда не завершает процесс сама: она возвращает ошибку или успех, а код выхода выбирает
/// приложение.
#[derive(Clone)]
pub struct Context {
    cancellation: CancellationToken,
    output: Output,
    log: LogHandle,
    terminal: Terminal,
    meta: Arc<AppMeta>,
    registry: Arc<Registry>,
}

impl Context {
    /// Собрать контекст; вызывается приложением.
    pub(crate) fn new(
        cancellation: CancellationToken,
        output: Output,
        log: LogHandle,
        terminal: Terminal,
        meta: Arc<AppMeta>,
        registry: Arc<Registry>,
    ) -> Self {
        Self {
            cancellation,
            output,
            log,
            terminal,
            meta,
            registry,
        }
    }

    /// Токен отмены команды.
    pub fn cancellation(&self) -> CancellationToken {
        self.cancellation.clone()
    }

    /// Дождаться отмены команды.
    pub fn cancelled(&self) -> impl Future<Output = ()> + Send + 'static {
        self.cancellation.clone().cancelled_owned()
    }

    /// Отменена ли команда.
    pub fn is_cancelled(&self) -> bool {
        self.cancellation.is_cancelled()
    }

    /// Приёмник вывода команды.
    pub fn output(&self) -> &Output {
        &self.output
    }

    /// Записать строку в вывод команды.
    ///
    /// # Ошибки
    ///
    /// Ошибка записи считается внутренней: вывод — часть работы утилиты.
    pub fn line(&self, text: impl AsRef<str>) -> Result<()> {
        self.output
            .line(text)
            .map_err(|error| Error::internal(format!("failed to write output: {error}")))
    }

    /// Записать текст без перевода строки.
    ///
    /// # Ошибки
    ///
    /// Ошибка записи считается внутренней.
    pub fn write(&self, text: &str) -> Result<()> {
        self.output
            .write(text)
            .map_err(|error| Error::internal(format!("failed to write output: {error}")))
    }

    /// Сбросить вывод команды.
    ///
    /// # Ошибки
    ///
    /// Ошибка записи считается внутренней.
    pub fn flush(&self) -> Result<()> {
        self.output
            .flush()
            .map_err(|error| Error::internal(format!("failed to flush output: {error}")))
    }

    /// Ручка журнала.
    pub fn log(&self) -> LogHandle {
        self.log
    }

    /// Терминал.
    pub fn terminal(&self) -> &Terminal {
        &self.terminal
    }

    /// Сведения о приложении.
    pub fn meta(&self) -> &AppMeta {
        &self.meta
    }

    /// Каталог команд приложения.
    pub fn commands(&self) -> impl Iterator<Item = &CommandInfo> {
        self.registry.commands()
    }

    /// Выполнить другую команду приложения с заданными аргументами.
    ///
    /// # Ошибки
    ///
    /// Неизвестная команда, ошибка разбора аргументов или ошибка выполнения.
    pub async fn dispatch(&self, name: &str, args: &[String]) -> Result<()> {
        let registry = Arc::clone(&self.registry);
        registry.dispatch(name, args, self.clone()).await
    }

    /// Контекст с другим приёмником вывода.
    pub fn with_output(&self, output: Output) -> Self {
        let mut context = self.clone();
        context.output = output;
        context
    }

    /// Контекст с другим токеном отмены.
    pub fn with_cancellation(&self, cancellation: CancellationToken) -> Self {
        let mut context = self.clone();
        context.cancellation = cancellation;
        context
    }
}
