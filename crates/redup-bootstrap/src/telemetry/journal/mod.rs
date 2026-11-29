//! Журнал: слой `tracing`, форматы строки и управление ими.
//!
//! Журнал получает события `tracing` и пишет по одной строке на событие — в формате JSON или для
//! человека. Граница уровня и формат меняются ручкой [`Logging`] на ходу; поток [`Capture`]
//! доставляет сообщения читателям; перехватчик паники пишет панику записью уровня `Error`.

mod event_data;
mod fatal;
mod human;
mod json;
mod layer;
mod panic_hook;
mod row;
mod span_context;
mod state;
#[cfg(test)]
mod tests;
mod timestamp;

pub(crate) use fatal::fatal;

use std::sync::Arc;
#[cfg(test)]
use std::sync::Mutex;

use time::OffsetDateTime;
use tokio::sync::broadcast;

use crate::telemetry::level::Level;
use crate::telemetry::logs_config::LogsConfig;
use crate::telemetry::service::Service;
use crate::telemetry::template::Template;

/// Часы журнала: текущий момент в UTC. В тестах время задаётся.
pub(crate) type Clock = Arc<dyn Fn() -> OffsetDateTime + Send + Sync>;

/// Часы системы.
pub(crate) fn system_clock() -> Clock {
    Arc::new(OffsetDateTime::now_utc)
}

/// Имя поля-маркера события уровня `Fatal`.
pub(crate) const FATAL: &str = "fatal";

/// Поле спана с идентификатором корреляции.
pub(crate) const CORRELATION_FIELD: &str = "correlation_id";
/// Поле спана с идентификатором трассировки.
pub(crate) const TRACE_FIELD: &str = "trace_id";
/// Поле спана с идентификатором отрезка.
pub(crate) const SPAN_FIELD: &str = "span_id";

/// Куда пишет журнал.
pub(crate) enum Output {
    /// Стандартный вывод.
    Stdout,
    /// Общий буфер — для проверок.
    #[cfg(test)]
    Buffer(Arc<Mutex<Vec<u8>>>),
}

/// Одно сообщение в потоке захвата.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogMessage {
    timestamp: OffsetDateTime,
    level: Level,
    message: String,
    correlation_id: Option<String>,
    exception: Option<String>,
}

impl LogMessage {
    /// Момент записи.
    pub fn timestamp(&self) -> OffsetDateTime {
        self.timestamp
    }

    /// Уровень.
    pub fn level(&self) -> Level {
        self.level
    }

    /// Текст сообщения.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Идентификатор корреляции, если событие произошло в запросе.
    pub fn correlation_id(&self) -> Option<&str> {
        self.correlation_id.as_deref()
    }

    /// Текст ошибки со стеком, если событие содержит ошибку.
    pub fn exception(&self) -> Option<&str> {
        self.exception.as_deref()
    }
}

/// Поток захвата сообщений журнала.
pub struct Capture {
    /// Приёмник.
    receiver: tokio::sync::broadcast::Receiver<LogMessage>,
    /// Нижняя граница уровня потока: сообщения ниже не выдаются.
    min_level: Level,
}

impl Capture {
    /// Следующее сообщение. `None` — журнал остановлен. Пропущенные из-за медленного читателя
    /// сообщения перепрыгиваются.
    pub async fn next(&mut self) -> Option<LogMessage> {
        loop {
            match self.receiver.recv().await {
                Ok(message) if message.level >= self.min_level => return Some(message),
                Ok(_) => continue,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }
}

/// Ручка управления журналом.
#[derive(Clone)]
pub struct Logging {
    /// Состояние.
    pub(crate) state: Arc<state::State>,
}

/// Журнал: слой `tracing` и управление им.
#[derive(Clone)]
pub(crate) struct Journal {
    /// Состояние.
    pub(crate) state: Arc<state::State>,
}

impl Journal {
    /// Журнал по настройкам `config` (шаблон `Auto` раскрыт по окружению), со сведениями о службе
    /// `service`, выводом `output` и часами `clock`.
    pub(crate) fn new(config: LogsConfig, service: Service, output: Output, clock: Clock) -> Self {
        Self {
            state: Arc::new(state::State::new(&config, &service, output, clock)),
        }
    }

    /// Ручка управления журналом.
    pub(crate) fn handle(&self) -> Logging {
        Logging {
            state: Arc::clone(&self.state),
        }
    }
}

impl Logging {
    /// Нижняя граница уровня.
    pub fn level(&self) -> Level {
        self.state.level()
    }

    /// Сменить нижнюю границу уровня. Действует на новые сообщения.
    pub fn set_level(&self, level: Level) {
        self.state.set_level(level);
    }

    /// Формат, как он задан.
    pub fn template(&self) -> Template {
        self.state.template()
    }

    /// Сменить формат. `Auto` раскрывается по окружению в момент смены.
    pub fn set_template(&self, template: Template) {
        self.state.set_template(template);
    }

    /// Открыть поток сообщений с уровнем не ниже `min_level`.
    pub fn capture(&self, min_level: Level) -> Capture {
        Capture {
            receiver: self.state.subscribe(),
            min_level,
        }
    }
}

/// Устанавливает перехватчик паники: запись `Error` с типом `Panic`, текстом, местом и стеком.
pub(crate) fn set_panic_hook() {
    panic_hook::install();
}
