//! Сценарии матрицы «режим наблюдения × инициализация».

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use super::common::{TestProbe, TransitionCount, settle, wait_state};
use crate::dependency::{CustomProbe, Dependencies, Init, WatchSettings};
use crate::watch_mode::WatchMode;
use redup_abstractions::{DependencyActivity, DependencyState};

/// Настройки наблюдения для тестов: пауза 10 мс, предел проверки 5 с (виртуальное время).
fn settings(mode: WatchMode) -> WatchSettings {
    WatchSettings::new(mode, Duration::from_millis(10), Duration::from_secs(5))
}

/// Зонд на флаге теста со счётчиком вызовов.
fn flag_probe(flag: Arc<AtomicBool>, calls: Arc<AtomicUsize>) -> CustomProbe {
    CustomProbe::new(move |_| {
        let flag = Arc::clone(&flag);
        let calls = Arc::clone(&calls);
        async move {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(flag.load(Ordering::SeqCst))
        }
    })
}

/// Зонд, всегда доступный, со счётчиком вызовов.
fn up_probe(calls: Arc<AtomicUsize>) -> CustomProbe {
    CustomProbe::new(move |_| {
        let calls = Arc::clone(&calls);
        async move {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(true)
        }
    })
}

/// Зонд, всегда недоступный, со счётчиком вызовов.
fn down_probe(calls: Arc<AtomicUsize>) -> CustomProbe {
    CustomProbe::new(move |_| {
        let calls = Arc::clone(&calls);
        async move {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(false)
        }
    })
}

/// Инициализация со счётчиком вызовов.
fn counting_init(counter: Arc<AtomicUsize>) -> Init {
    Init::once(move || {
        let counter = Arc::clone(&counter);
        async move {
            counter.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    })
}

#[tokio::test(start_paused = true)]
async fn full_probe_false_stays_pending_and_gates() {
    let mut deps = Dependencies::new("Mod", settings(WatchMode::Full));
    let probe = TestProbe::new();
    let dep = deps.builder("pg").probe(probe.clone()).start().unwrap();
    probe.down();
    settle(20).await;
    let info = dep.info();
    assert_eq!(info.state(), DependencyState::Pending);
    assert!(info.gating());
    assert_eq!(info.activity(), DependencyActivity::Active);
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn full_probe_true_goes_up() {
    let mut deps = Dependencies::new("Mod", settings(WatchMode::Full));
    let probe = TestProbe::new();
    let dep = deps.builder("pg").probe(probe.clone()).start().unwrap();
    probe.up();
    let info = wait_state(&dep, DependencyState::Up).await;
    assert_eq!(info.state(), DependencyState::Up);
    // В режиме `Full` зависимость продолжает влиять на старт; вклад в фазу отсутствует, потому что
    // зависимость `Up`.
    assert!(info.gating());
    assert_eq!(info.last_error(), None);
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn full_failure_after_up_keeps_gating() {
    let mut deps = Dependencies::new("Mod", settings(WatchMode::Full));
    let probe = TestProbe::new();
    let dep = deps.builder("pg").probe(probe.clone()).start().unwrap();
    probe.up();
    wait_state(&dep, DependencyState::Up).await;
    probe.down();
    let info = wait_state(&dep, DependencyState::Down).await;
    // В режиме `Full` гействие сохраняется и после первого `Up`.
    assert!(info.gating());
    assert_eq!(info.last_error(), Some("neighbor is down"));
    probe.up();
    let info = wait_state(&dep, DependencyState::Up).await;
    assert!(info.gating(), "в `Full` влияние на старт не снимается");
    assert_eq!(info.last_error(), None);
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn full_death_of_live_dependency_does_not_flap() {
    let mut deps = Dependencies::new("Mod", settings(WatchMode::Full));
    let probe = TestProbe::new();
    let dep = deps.builder("pg").probe(probe.clone()).start().unwrap();
    let transitions = TransitionCount::new(&dep);

    probe.up();
    wait_state(&dep, DependencyState::Up).await;
    probe.down();
    wait_state(&dep, DependencyState::Down).await;
    settle(30).await;
    assert_eq!(transitions.total(), 2, "один переход Up→Down");

    probe.up();
    wait_state(&dep, DependencyState::Up).await;
    settle(30).await;
    assert_eq!(transitions.total(), 3, "один переход Down→Up");

    probe.down();
    wait_state(&dep, DependencyState::Down).await;
    probe.up();
    wait_state(&dep, DependencyState::Up).await;
    settle(30).await;
    assert_eq!(transitions.total(), 5, "без лишних флапов");
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn full_init_only_completes() {
    let mut deps = Dependencies::new("Mod", settings(WatchMode::Full));
    let attempts = Arc::new(AtomicUsize::new(0));
    let dep = deps
        .builder("migrate")
        .init(counting_init(Arc::clone(&attempts)))
        .start()
        .unwrap();
    let info = wait_state(&dep, DependencyState::Up).await;
    assert_eq!(info.state(), DependencyState::Up);
    assert_eq!(info.activity(), DependencyActivity::Completed);
    assert!(info.gating(), "в `Full` влияние на старт остаётся");
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    settle(20).await;
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn full_init_retries_until_third_attempt() {
    let mut deps = Dependencies::new("Mod", settings(WatchMode::Full));
    let attempts = Arc::new(AtomicUsize::new(0));
    let counts = Arc::clone(&attempts);
    let dep = deps
        .builder("migrate")
        .init(Init::once(move || {
            let counts = Arc::clone(&counts);
            async move {
                let attempt = counts.fetch_add(1, Ordering::SeqCst) + 1;
                if attempt < 3 {
                    Err(format!("init attempt {attempt} failed").into())
                } else {
                    Ok(())
                }
            }
        }))
        .start()
        .unwrap();

    // До успеха: Initializing с последней ошибкой; старт удерживается.
    let info = wait_state(&dep, DependencyState::Initializing).await;
    assert!(info.gating(), "незавершённая инициализация держит старт");
    let info = wait_error_contains(&dep, "init attempt 2 failed").await;
    assert_eq!(info.state(), DependencyState::Initializing);

    let info = wait_state(&dep, DependencyState::Up).await;
    assert_eq!(info.state(), DependencyState::Up);
    assert_eq!(attempts.load(Ordering::SeqCst), 3);
    assert_eq!(info.last_error(), None, "последняя ошибка очищена");
    deps.shutdown().await;
}

/// Дождаться, пока в последней ошибке зависимости появится подстрока.
async fn wait_error_contains(
    dependency: &redup_abstractions::Dependency,
    expected: &str,
) -> redup_abstractions::DependencyInfo {
    let mut changes = dependency.subscribe();
    tokio::time::timeout(Duration::from_secs(120), async {
        loop {
            let info = changes.borrow().clone();
            if info
                .last_error()
                .is_some_and(|error| error.contains(expected))
            {
                return info;
            }
            changes
                .changed()
                .await
                .expect("dependency channel stays open");
        }
    })
    .await
    .expect("error text is reached in virtual time")
}

#[tokio::test(start_paused = true)]
async fn full_init_once_is_not_repeated_across_reconnect() {
    let mut deps = Dependencies::new("Mod", settings(WatchMode::Full));
    let probe = TestProbe::new();
    let attempts = Arc::new(AtomicUsize::new(0));
    let dep = deps
        .builder("pg")
        .probe(probe.clone())
        .init(counting_init(Arc::clone(&attempts)))
        .start()
        .unwrap();

    probe.up();
    wait_state(&dep, DependencyState::Up).await;
    probe.down();
    wait_state(&dep, DependencyState::Down).await;
    probe.up();
    wait_state(&dep, DependencyState::Up).await;
    settle(30).await;
    assert_eq!(attempts.load(Ordering::SeqCst), 1, "init ровно один раз");
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn full_init_on_each_reconnect_repeats() {
    let mut deps = Dependencies::new("Mod", settings(WatchMode::Full));
    let probe = TestProbe::new();
    let attempts = Arc::new(AtomicUsize::new(0));
    let counts = Arc::clone(&attempts);
    let dep = deps
        .builder("pg")
        .probe(probe.clone())
        .init(Init::each_reconnect(move || {
            let counts = Arc::clone(&counts);
            async move {
                counts.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        }))
        .start()
        .unwrap();

    probe.up();
    wait_state(&dep, DependencyState::Up).await;
    probe.down();
    wait_state(&dep, DependencyState::Down).await;
    probe.up();
    wait_state(&dep, DependencyState::Up).await;
    settle(30).await;
    assert_eq!(
        attempts.load(Ordering::SeqCst),
        2,
        "init на каждом восстановлении"
    );
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn full_incomplete_init_gates_then_up() {
    let mut deps = Dependencies::new("Mod", settings(WatchMode::Full));
    let gate = Arc::new(tokio::sync::Notify::new());
    let release = Arc::clone(&gate);
    let probe = TestProbe::new();
    let dep = deps
        .builder("pg")
        .probe(probe.clone())
        .init(Init::once(move || {
            let release = Arc::clone(&release);
            async move {
                release.notified().await;
                Ok(())
            }
        }))
        .start()
        .unwrap();

    probe.up();
    let info = wait_state(&dep, DependencyState::Initializing).await;
    assert!(info.gating(), "незавершённая инициализация держит старт");

    gate.notify_one();
    let info = wait_state(&dep, DependencyState::Up).await;
    assert!(info.gating(), "в `Full` влияние на старт остаётся");
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn startup_gates_until_first_up_then_stops() {
    let mut deps = Dependencies::new("Mod", settings(WatchMode::Startup));
    let flag = Arc::new(AtomicBool::new(false));
    let calls = Arc::new(AtomicUsize::new(0));
    let dep = deps
        .builder("pg")
        .probe(flag_probe(Arc::clone(&flag), Arc::clone(&calls)))
        .start()
        .unwrap();

    // До первого успеха: Pending; старт удерживается, зонд повторяет пробу.
    settle(30).await;
    assert_eq!(dep.state(), DependencyState::Pending);
    assert!(dep.info().gating());
    assert!(calls.load(Ordering::SeqCst) >= 1, "проба повторяется");

    flag.store(true, Ordering::SeqCst);
    let info = wait_state(&dep, DependencyState::Up).await;
    assert!(!info.gating(), "первый успех снимает удержание старта");
    assert_eq!(info.activity(), DependencyActivity::Completed);

    // Падение соседа больше не меняет состояние и не даёт проблем.
    flag.store(false, Ordering::SeqCst);
    settle(60).await;
    assert_eq!(dep.state(), DependencyState::Up);
    assert_eq!(dep.info().last_error(), None);

    // Вызовы проверки замирают: зонд остановлен.
    let frozen = calls.load(Ordering::SeqCst);
    settle(60).await;
    assert_eq!(
        calls.load(Ordering::SeqCst),
        frozen,
        "вызовы проверки замирают после остановки зонда"
    );
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn startup_with_init_runs_init_once() {
    let mut deps = Dependencies::new("Mod", settings(WatchMode::Startup));
    let attempts = Arc::new(AtomicUsize::new(0));
    let dep = deps
        .builder("pg")
        .probe(up_probe(Arc::new(AtomicUsize::new(0))))
        .init(counting_init(Arc::clone(&attempts)))
        .start()
        .unwrap();

    let info = wait_state(&dep, DependencyState::Up).await;
    assert!(!info.gating());
    assert_eq!(info.activity(), DependencyActivity::Completed);
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn startup_then_observe_down_after_up_without_gate() {
    let mut deps = Dependencies::new("Mod", settings(WatchMode::StartupThenObserve));
    let probe = TestProbe::new();
    let dep = deps.builder("report").probe(probe.clone()).start().unwrap();

    settle(20).await;
    assert_eq!(dep.state(), DependencyState::Pending);
    assert!(dep.info().gating());

    probe.up();
    let info = wait_state(&dep, DependencyState::Up).await;
    assert!(
        !info.gating(),
        "после первого Up старт больше не удерживается"
    );
    assert_eq!(info.activity(), DependencyActivity::Active);

    probe.down();
    let info = wait_state(&dep, DependencyState::Down).await;
    assert!(
        !info.gating(),
        "наблюдение для сведения не удерживает старт"
    );
    assert_eq!(info.last_error(), Some("neighbor is down"));
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn placebo_stubs_probe_and_runs_init() {
    let mut deps = Dependencies::new("Mod", settings(WatchMode::Placebo));
    let calls = Arc::new(AtomicUsize::new(0));
    let attempts = Arc::new(AtomicUsize::new(0));
    let dep = deps
        .builder("pg")
        .probe(down_probe(Arc::clone(&calls)))
        .init(counting_init(Arc::clone(&attempts)))
        .start()
        .unwrap();

    let info = wait_state(&dep, DependencyState::Up).await;
    assert_eq!(info.state(), DependencyState::Up);
    assert_eq!(info.activity(), DependencyActivity::Placebo);
    assert!(!info.gating());
    assert_eq!(attempts.load(Ordering::SeqCst), 1, "init выполняется");
    settle(40).await;
    assert_eq!(calls.load(Ordering::SeqCst), 0, "зонд не запускается");
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn placebo_incomplete_init_gates_then_up() {
    let mut deps = Dependencies::new("Mod", settings(WatchMode::Placebo));
    let gate = Arc::new(tokio::sync::Notify::new());
    let release = Arc::clone(&gate);
    let probe = TestProbe::new();
    let dep = deps
        .builder("pg")
        .probe(probe.clone())
        .init(Init::once(move || {
            let release = Arc::clone(&release);
            async move {
                release.notified().await;
                Ok(())
            }
        }))
        .start()
        .unwrap();

    let info = wait_state(&dep, DependencyState::Initializing).await;
    assert!(info.gating(), "незавершённая инициализация держит старт");
    assert_eq!(info.activity(), DependencyActivity::Placebo);

    gate.notify_one();
    let info = wait_state(&dep, DependencyState::Up).await;
    assert!(!info.gating());
    assert_eq!(info.activity(), DependencyActivity::Placebo);
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn placebo_factory_full_override_watches() {
    let mut deps = Dependencies::new("Mod", settings(WatchMode::Placebo));
    let probe = TestProbe::new();
    let dep = deps
        .builder("pg")
        .probe(probe.clone())
        .mode(WatchMode::Full)
        .start()
        .unwrap();
    let neighbor = deps
        .builder("cache")
        .probe(TestProbe::new())
        .start()
        .unwrap();

    // Переопределённая зависимость наблюдается зондом.
    probe.up();
    let info = wait_state(&dep, DependencyState::Up).await;
    assert_eq!(info.activity(), DependencyActivity::Active);
    probe.down();
    let info = wait_state(&dep, DependencyState::Down).await;
    assert_eq!(info.activity(), DependencyActivity::Active);

    // Сосед без переопределения остаётся под фабрикой: Up без зонда.
    let info = wait_state(&neighbor, DependencyState::Up).await;
    assert_eq!(info.activity(), DependencyActivity::Placebo);
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn full_factory_startup_override_stops_after_up() {
    let mut deps = Dependencies::new("Mod", settings(WatchMode::Full));
    let calls = Arc::new(AtomicUsize::new(0));
    let dep = deps
        .builder("pg")
        .probe(up_probe(Arc::clone(&calls)))
        .mode(WatchMode::Startup)
        .start()
        .unwrap();

    let info = wait_state(&dep, DependencyState::Up).await;
    assert_eq!(info.activity(), DependencyActivity::Completed);
    let frozen = calls.load(Ordering::SeqCst);
    settle(60).await;
    assert_eq!(
        calls.load(Ordering::SeqCst),
        frozen,
        "зонд остановлен после первого Up"
    );
    deps.shutdown().await;
}
