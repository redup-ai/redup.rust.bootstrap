//! Общее состояние журнала утилиты: настройки, приёмник и время старта.
//!
//! Подписчик `tracing` устанавливается один раз на процесс; последующие запуски приложения лишь
//! меняют настройки. Это позволяет утилите перезапускать команды и тестам — несколько сценариев
//! подряд.

use std::sync::{Arc, OnceLock, RwLock};
use std::time::Instant;

use super::config::LogConfig;
use super::layer::CliLayer;
use super::level::Level;
use super::sink::{LogSink, NullSink};
use tracing_subscriber::layer::SubscriberExt as _;

/// Состояние журнала процесса.
pub(crate) struct Global {
    config: RwLock<LogConfig>,
    sink: RwLock<Arc<dyn LogSink>>,
    started: Instant,
}

static GLOBAL: OnceLock<Global> = OnceLock::new();

/// Установить подписчика и вернуть общее состояние.
///
/// Если подписчик уже установлен другим кодом, слой утилиты не подключается: журнал утилиты
/// остаётся пустым, но приложение продолжает работать.
pub(crate) fn install() -> &'static Global {
    GLOBAL.get_or_init(|| {
        let global = Global {
            config: RwLock::new(LogConfig::default()),
            sink: RwLock::new(Arc::new(NullSink)),
            started: Instant::now(),
        };
        let subscriber = tracing_subscriber::registry().with(CliLayer);
        let _ = tracing::subscriber::set_global_default(subscriber);
        global
    })
}

/// Общее состояние, если журнал уже установлен.
pub(crate) fn get() -> Option<&'static Global> {
    GLOBAL.get()
}

impl Global {
    /// Текущие настройки.
    pub(crate) fn config(&self) -> LogConfig {
        match self.config.read() {
            Ok(config) => *config,
            Err(poisoned) => *poisoned.into_inner(),
        }
    }

    /// Заменить настройки.
    pub(crate) fn set_config(&self, config: LogConfig) {
        match self.config.write() {
            Ok(mut current) => *current = config,
            Err(poisoned) => *poisoned.into_inner() = config,
        }
    }

    /// Заменить границу уровня; вернуть значение до замены.
    pub(crate) fn set_level(&self, level: Level) -> Level {
        let mut config = self.config();
        let previous = config.level;
        config.level = level;
        self.set_config(config);
        previous
    }

    /// Текущая граница уровня.
    pub(crate) fn level(&self) -> Level {
        self.config().level
    }

    /// Действующий приёмник строк.
    pub(crate) fn sink(&self) -> Arc<dyn LogSink> {
        match self.sink.read() {
            Ok(sink) => Arc::clone(&sink),
            Err(poisoned) => Arc::clone(&poisoned.into_inner()),
        }
    }

    /// Заменить приёмник строк.
    pub(crate) fn set_sink(&self, sink: Arc<dyn LogSink>) {
        match self.sink.write() {
            Ok(mut current) => *current = sink,
            Err(poisoned) => *poisoned.into_inner() = sink,
        }
    }

    /// Момент установки журнала — начало отсчёта времени процесса.
    pub(crate) fn started(&self) -> Instant {
        self.started
    }
}
