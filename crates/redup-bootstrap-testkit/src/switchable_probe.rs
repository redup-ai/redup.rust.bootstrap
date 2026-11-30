//! Зонд-подмена: доступность соседа переключает проверка.

use async_trait::async_trait;
use redup_abstractions::{Observation, Probe, ProbeSettings};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// Текст недоступности подменяемого соседа.
const DOWN: &str = "the fake dependency is down";

/// Ручка зонда-подмены.
#[derive(Debug)]
pub struct ProbeSwitch {
    states: watch::Sender<Observation>,
}

impl ProbeSwitch {
    /// Объявить соседа доступным или недоступным.
    pub fn set(&self, available: bool) {
        self.states.send_replace(if available {
            Observation::up()
        } else {
            Observation::down(DOWN)
        });
    }

    /// Объявить произвольное наблюдение.
    pub fn set_observation(&self, observation: Observation) {
        self.states.send_replace(observation);
    }
}

/// Зонд, состояние которого задаёт проверка.
#[derive(Debug)]
pub struct SwitchableProbe {
    states: watch::Receiver<Observation>,
}

impl SwitchableProbe {
    /// Зонд с начальным состоянием `available` и ручкой управления.
    pub fn new(available: bool) -> (Self, ProbeSwitch) {
        let (states, receiver) = watch::channel(if available {
            Observation::up()
        } else {
            Observation::down(DOWN)
        });
        (Self { states: receiver }, ProbeSwitch { states })
    }
}

#[async_trait]
impl Probe for SwitchableProbe {
    async fn run(
        &self,
        _settings: &ProbeSettings,
        states: watch::Sender<Observation>,
        token: CancellationToken,
    ) {
        let mut states_source = self.states.clone();
        let _ = states.send_replace(states_source.borrow_and_update().clone());
        loop {
            tokio::select! {
                _ = token.cancelled() => return,
                changed = states_source.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let observation = states_source.borrow_and_update().clone();
                    states.send_replace(observation);
                }
            }
        }
    }
}
