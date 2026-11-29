//! Требование остановить инстанс.

use tokio::sync::watch;

/// Почему инстанс прекращает работу.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    /// Сигнал операционной системы.
    Signal,
    /// Требование с пояснением: команда управления или учения.
    Request(String),
    /// Требование с пояснением без дренажа: команда управления с признаком `failFast`.
    RequestFast(String),
    /// Фатальная ошибка: продолжать работу опасно, например есть риск повредить данные.
    Fatal(String),
    /// Нехватка памяти, которую не исправить.
    Apoptosis(String),
}

/// Сигнал остановки. Первое требование задаёт причину, остальные её не меняют.
#[derive(Clone)]
pub(crate) struct Halt {
    stop: watch::Sender<Option<Stop>>,
}

impl Halt {
    pub(crate) fn new() -> Self {
        Self {
            stop: watch::Sender::new(None),
        }
    }

    /// Требует остановки. Возвращает `false`, если причина уже задана.
    pub(crate) fn stop(&self, stop: Stop) -> bool {
        self.stop.send_if_modified(|current| {
            if current.is_some() {
                false
            } else {
                *current = Some(stop);
                true
            }
        })
    }

    /// Причина остановки, если она уже задана.
    #[cfg(test)]
    pub(crate) fn get(&self) -> Option<Stop> {
        self.stop.borrow().clone()
    }

    /// Ждёт причину остановки и возвращает её.
    pub(crate) async fn wait(&self) -> Stop {
        let mut stop = self.stop.subscribe();
        loop {
            if let Some(stop) = stop.borrow().clone() {
                return stop;
            }
            if stop.changed().await.is_err() {
                return Stop::Request("the instance is dropped".to_owned());
            }
        }
    }
}
