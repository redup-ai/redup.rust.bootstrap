//! Общее состояние журнала: граница уровня, формат, вывод и канал захвата.
//!
//! Граница уровня и формат хранятся в атомарных переменных: горячий путь слоя читает их без
//! блокировок, ручки меняют их из любого потока.

use std::io::IsTerminal;
use std::io::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

use time::OffsetDateTime;
use tokio::sync::broadcast;

use super::Clock;
use super::LogMessage;
use super::Output;
use crate::telemetry::level::Level;
use crate::telemetry::logs_config::LogsConfig;
use crate::telemetry::service::Service;
use crate::telemetry::template::Template;

/// Ёмкость канала захвата.
const CAPACITY: usize = 1024;

/// Состояние, общее для журнала и его ручки.
pub(crate) struct State {
    /// Нижняя граница уровня: код варианта [`Level`].
    level: AtomicU8,
    /// Формат, как он задан: код варианта [`Template`].
    template_given: AtomicU8,
    /// Действующий формат: `Auto` раскрыт по окружению, код варианта [`Template`].
    template_active: AtomicU8,
    /// Раскрашивать человекочитаемую строку: вывод на стандартный поток, если тот — терминал.
    color: bool,
    /// Часы журнала.
    clock: Clock,
    /// Имя службы.
    service_name: String,
    /// Версия службы.
    service_version: String,
    /// Имя узла.
    hostname: String,
    /// Куда пишутся строки.
    output: Output,
    /// Замок записи: строки идут по одной, каждая — одним `write_all`.
    write_lock: Mutex<()>,
    /// Канал захвата.
    capture: broadcast::Sender<LogMessage>,
}

impl State {
    /// Состояние по настройкам, сведениям о службе, выводу и часам.
    pub(crate) fn new(
        config: &LogsConfig,
        service: &Service,
        output: Output,
        clock: Clock,
    ) -> Self {
        let color = matches!(output, Output::Stdout) && std::io::stdout().is_terminal();
        let (capture, _) = broadcast::channel(CAPACITY);
        Self {
            level: AtomicU8::new(level_code(config.level())),
            template_given: AtomicU8::new(template_code(config.template())),
            template_active: AtomicU8::new(template_code(config.template().resolved())),
            color,
            clock,
            service_name: service.name().to_owned(),
            service_version: service.version().to_owned(),
            hostname: crate::telemetry::service::hostname(),
            output,
            write_lock: Mutex::new(()),
            capture,
        }
    }

    /// Нижняя граница уровня.
    pub(crate) fn level(&self) -> Level {
        level_of_code(self.level.load(Ordering::Relaxed))
    }

    /// Сменить нижнюю границу уровня.
    pub(crate) fn set_level(&self, level: Level) {
        self.level.store(level_code(level), Ordering::Relaxed);
    }

    /// Код границы уровня: читается на горячем пути без блокировок.
    pub(crate) fn level_code(&self) -> u8 {
        self.level.load(Ordering::Relaxed)
    }

    /// Формат, как он задан.
    pub(crate) fn template(&self) -> Template {
        template_of_code(self.template_given.load(Ordering::Relaxed))
    }

    /// Сменить формат: `Auto` раскрывается по окружению в момент смены.
    pub(crate) fn set_template(&self, template: Template) {
        self.template_given
            .store(template_code(template), Ordering::Relaxed);
        self.template_active
            .store(template_code(template.resolved()), Ordering::Relaxed);
    }

    /// Действующий формат: `Auto` уже раскрыт.
    pub(crate) fn active_template(&self) -> Template {
        template_of_code(self.template_active.load(Ordering::Relaxed))
    }

    /// Текущий момент по часам журнала.
    pub(crate) fn now(&self) -> OffsetDateTime {
        (self.clock)()
    }

    /// Имя, версия службы и имя узла.
    pub(crate) fn service(&self) -> (&str, &str, &str) {
        (&self.service_name, &self.service_version, &self.hostname)
    }

    /// Раскрашивать ли человекочитаемую строку.
    pub(crate) fn color(&self) -> bool {
        self.color
    }

    /// Пишет строку целиком: под замком, одним `write_all`.
    pub(crate) fn write_line(&self, line: &str) {
        let _guard = self
            .write_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match &self.output {
            Output::Stdout => {
                let stdout = std::io::stdout();
                let mut sink = stdout.lock();
                let _ = sink.write_all(line.as_bytes());
                let _ = sink.flush();
            }
            #[cfg(test)]
            Output::Buffer(buffer) => {
                let mut sink = buffer
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let _ = sink.write_all(line.as_bytes());
            }
        }
    }

    /// Есть ли получатели в канале захвата.
    pub(crate) fn capture_has_receivers(&self) -> bool {
        self.capture.receiver_count() > 0
    }

    /// Отправляет сообщение в канал захвата: без получателей ничего не стоит.
    pub(crate) fn broadcast(&self, message: LogMessage) {
        if !self.capture_has_receivers() {
            return;
        }
        let _ = self.capture.send(message);
    }

    /// Открывает новый поток захвата.
    pub(crate) fn subscribe(&self) -> broadcast::Receiver<LogMessage> {
        self.capture.subscribe()
    }
}

/// Код уровня: номер варианта от подробного к важному.
pub(crate) fn level_code(level: Level) -> u8 {
    level as u8
}

/// Уровень по коду.
pub(crate) fn level_of_code(code: u8) -> Level {
    match code {
        0 => Level::Trace,
        1 => Level::Debug,
        2 => Level::Info,
        3 => Level::Warn,
        4 => Level::Error,
        5 => Level::Fatal,
        _ => Level::Off,
    }
}

/// Код формата: номер варианта.
pub(crate) fn template_code(template: Template) -> u8 {
    template as u8
}

/// Формат по коду.
pub(crate) fn template_of_code(code: u8) -> Template {
    match code {
        1 => Template::Human,
        2 => Template::Json,
        _ => Template::Auto,
    }
}
