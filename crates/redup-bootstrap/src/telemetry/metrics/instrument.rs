//! Состояние инструмента, общее всем его привязкам.

use std::sync::{Mutex, MutexGuard};

use crate::telemetry::metrics::error::MetricError;
use crate::telemetry::metrics::labels::Labels;
use crate::telemetry::metrics::names::check_label_name;

/// Состояние инструмента, общее всем его привязкам: семейство метрик и запомненный состав имён
/// меток.
///
/// Семейство у инструмента одно; привязки (`with`) отличаются лишь набором меток и пишут в ряды
/// того же семейства.
#[derive(Debug)]
pub(crate) struct InstrumentState<F> {
    /// Имя метрики: для текстов ошибок.
    pub(crate) name: String,
    /// Семейство метрик клиента Prometheus.
    pub(crate) family: F,
    /// Состав имён меток, запомненный первой удачной привязкой.
    composition: Mutex<Option<Vec<String>>>,
}

impl<F> InstrumentState<F> {
    /// Состояние инструмента с семейством `family`; состав меток ещё не запомнен.
    pub(crate) fn new(name: String, family: F) -> Self {
        Self {
            name,
            family,
            composition: Mutex::new(None),
        }
    }

    /// Проверяет набор меток привязки: имена корректны и не зарезервированы, состав имён тот же,
    /// что запомнен первыми привязками. Пустой набор допустим всегда и состав не меняет.
    pub(crate) fn bind(&self, labels: &Labels) -> Result<(), MetricError> {
        let names = labels.names();
        for name in &names {
            check_label_name(name)?;
        }
        if names.is_empty() {
            return Ok(());
        }
        let mut composition = lock_mutex(&self.composition);
        match composition.as_ref() {
            Some(remembered) if *remembered != names => Err(MetricError::new(format!(
                "metric '{}': label names {:?} do not match the bound label names {:?}",
                self.name, names, remembered
            ))),
            Some(_) => Ok(()),
            None => {
                *composition = Some(names.iter().map(|name| (*name).to_owned()).collect());
                Ok(())
            }
        }
    }
}

/// Блокирует мьютекс, переживая отравление паникой внутри него.
pub(crate) fn lock_mutex<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
