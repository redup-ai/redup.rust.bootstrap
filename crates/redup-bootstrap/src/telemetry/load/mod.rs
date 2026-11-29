//! Нагрузка: учёт времени работы и скользящие средние.

use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use crate::telemetry::load::average::PERIOD;

mod average;
mod kind;

pub use crate::telemetry::load::average::Average;
pub use crate::telemetry::load::kind::LoadKind;

/// Нагрузка инстанса: суммарное время работы трёх видов, число идущих отрезков и скользящие
/// средние.
///
/// Отрезок работы учитывается охранником [`Work`]: время добавляется к суммарному, когда охранник
/// освобождается — при любом исходе работы, включая панику.
#[derive(Debug, Clone)]
pub struct Load {
    shared: Arc<Shared>,
}

/// Состояние нагрузки: наносекунды нарастающим итогом, число отрезков в работе и средние.
#[derive(Debug)]
struct Shared {
    totals: [AtomicU64; 3],
    in_flight: [AtomicI64; 3],
    averages: Mutex<[Average; 3]>,
    last: Mutex<[u64; 3]>,
}

/// Отрезок работы: учитывается в нагрузке, когда освобождается.
#[must_use = "отрезок учитывается в нагрузке только пока охранник жив"]
#[derive(Debug)]
pub struct Work {
    shared: Arc<Shared>,
    kind: LoadKind,
    started: tokio::time::Instant,
}

impl Drop for Work {
    fn drop(&mut self) {
        let elapsed = self.started.elapsed();
        let index = self.kind.index();
        self.shared.in_flight[index].fetch_sub(1, Ordering::Relaxed);
        let nanos = u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX);
        self.shared.totals[index].fetch_add(nanos, Ordering::Relaxed);
    }
}

impl Load {
    /// Пустая нагрузка: все суммы нулевые.
    pub(crate) fn new() -> Self {
        Self {
            shared: Arc::new(Shared {
                totals: [const { AtomicU64::new(0) }; 3],
                in_flight: [const { AtomicI64::new(0) }; 3],
                averages: Mutex::new([Average::ZERO; 3]),
                last: Mutex::new([0; 3]),
            }),
        }
    }

    /// Начать отрезок работы вида `kind`. Охранник освобождается, когда работа закончена.
    pub fn work(&self, kind: LoadKind) -> Work {
        let index = kind.index();
        self.shared.in_flight[index].fetch_add(1, Ordering::Relaxed);
        Work {
            shared: Arc::clone(&self.shared),
            kind,
            started: tokio::time::Instant::now(),
        }
    }

    /// Суммарное время работы вида `kind` с момента старта инстанса.
    pub fn total(&self, kind: LoadKind) -> Duration {
        Duration::from_nanos(self.shared.totals[kind.index()].load(Ordering::Relaxed))
    }

    /// Число отрезков работы вида `kind` в работе.
    pub fn in_flight(&self, kind: LoadKind) -> u64 {
        u64::try_from(self.shared.in_flight[kind.index()].load(Ordering::Relaxed)).unwrap_or(0)
    }

    /// Скользящие средние нагрузки вида `kind`.
    pub fn average(&self, kind: LoadKind) -> Average {
        locked(&self.shared.averages)[kind.index()]
    }

    /// Пересчитывает средние каждые 5 секунд, пока не отменён `token`.
    pub(crate) async fn run(self, token: CancellationToken) {
        let mut ticks = tokio::time::interval(PERIOD);
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticks.tick().await;
            if token.is_cancelled() {
                return;
            }
            self.recompute();
        }
    }

    /// Замер за последний период: прирост каждой суммы делится на период и подмешивается в средние.
    fn recompute(&self) {
        let mut last = locked(&self.shared.last);
        let mut averages = locked(&self.shared.averages);
        for (index, average) in averages.iter_mut().enumerate() {
            let total = self.shared.totals[index].load(Ordering::Relaxed);
            let delta = Duration::from_nanos(total.saturating_sub(last[index]));
            average.update(delta, PERIOD);
            last[index] = total;
        }
    }
}

/// Читает значение под взаимным исключением. Паника, повредившая исключение, чтению не мешает.
fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl redup_bootstrap_client::CallLoad for Load {
    fn begin(&self) -> redup_bootstrap_client::LoadGuard {
        redup_bootstrap_client::LoadGuard::new(self.work(LoadKind::Outgoing))
    }
}

#[cfg(test)]
mod tests {
    use std::panic::AssertUnwindSafe;

    use tokio::time::Instant;
    use tokio_util::sync::CancellationToken;

    use super::{Load, LoadKind};

    #[tokio::test(start_paused = true)]
    async fn work_is_counted_when_the_guard_is_released() {
        let load = Load::new();
        {
            let _work = load.work(LoadKind::Worker);
            assert_eq!(load.in_flight(LoadKind::Worker), 1);
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
        assert_eq!(load.in_flight(LoadKind::Worker), 0);
        assert_eq!(
            load.total(LoadKind::Worker),
            std::time::Duration::from_secs(2)
        );
        assert_eq!(load.total(LoadKind::Incoming), std::time::Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn averages_follow_the_work_rate() {
        let load = Load::new();
        let token = CancellationToken::new();
        tokio::spawn(load.clone().run(token.clone()));
        {
            let _work = load.work(LoadKind::Incoming);
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
        assert_eq!(load.average(LoadKind::Incoming).one_minute(), 0.0);
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        let expected = 0.4 * (1.0 - (-5.0f64 / 60.0).exp());
        assert!((load.average(LoadKind::Incoming).one_minute() - expected).abs() < 1e-9);
        assert_eq!(load.average(LoadKind::Outgoing).one_minute(), 0.0);
        token.cancel();
    }

    #[tokio::test(start_paused = true)]
    async fn work_overlapping_in_time_is_summed() {
        let load = Load::new();
        let first = load.work(LoadKind::Incoming);
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let second = load.work(LoadKind::Incoming);
        assert_eq!(load.in_flight(LoadKind::Incoming), 2);
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        drop(first);
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        drop(second);
        // Первый отрезок длился 2 секунды, второй — тоже 2.
        assert_eq!(
            load.total(LoadKind::Incoming),
            std::time::Duration::from_secs(4)
        );
    }

    #[tokio::test]
    async fn panic_while_working_still_counts_the_work() {
        let load = Load::new();
        let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
            let _work = load.work(LoadKind::Outgoing);
            std::panic::resume_unwind(Box::new("a failure in the work"));
        }));
        assert!(outcome.is_err());
        assert_eq!(load.in_flight(LoadKind::Outgoing), 0);
        assert!(load.total(LoadKind::Outgoing) < std::time::Duration::from_secs(1));
    }

    #[tokio::test(start_paused = true)]
    async fn guard_uses_the_runtime_clock() {
        let load = Load::new();
        let start = Instant::now();
        let work = load.work(LoadKind::Worker);
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        drop(work);
        assert_eq!(
            load.total(LoadKind::Worker),
            start.elapsed().max(std::time::Duration::from_millis(1500))
        );
    }
}
