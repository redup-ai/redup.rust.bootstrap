//! Проверка журнала утилиты настоящим подписчиком.

use std::sync::{Arc, Mutex};

use redup_cliar::logging::{Level, LogConfig, LogSink};

struct Collect(Arc<Mutex<Vec<String>>>);

impl LogSink for Collect {
    fn log(&self, _level: Level, line: &str) {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(line.to_owned());
    }

    fn flush(&self) {}
}

#[test]
fn messages_reach_the_sink() {
    let records = Arc::new(Mutex::new(Vec::new()));
    redup_cliar::logging::install_for_test(
        LogConfig::default(),
        Arc::new(Collect(Arc::clone(&records))),
    );
    tracing::error!("boom");
    let records = records
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    assert!(
        records.iter().any(|line| line.contains("boom")),
        "{records:?}"
    );
}
