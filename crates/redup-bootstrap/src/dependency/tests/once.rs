//! Сценарии режима `once`: одна проба при старте, результат на здоровье не влияет.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::future::pending;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::common::{settle, wait_error, wait_state};
use crate::dependency::{CustomProbe, Dependencies, Init, WatchSettings};
use crate::watch_mode::WatchMode;
use redup_abstractions::{DependencyActivity, DependencyState};

/// Настройки наблюдения для тестов `Once`: пауза 10 мс, предел пробы задаётся отдельно.
fn settings(timeout: Duration) -> WatchSettings {
    WatchSettings::new(WatchMode::Once, Duration::from_millis(10), timeout)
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
async fn once_trial_success_is_logged_once() {
    let mut deps = Dependencies::new("Mod", settings(Duration::from_secs(5)));
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let attempts = Arc::new(AtomicUsize::new(0));
    let dep = deps
        .builder("report")
        .probe(CustomProbe::new(move |_| {
            let counted = Arc::clone(&counted);
            async move {
                counted.fetch_add(1, Ordering::SeqCst);
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(true)
            }
        }))
        .init(counting_init(Arc::clone(&attempts)))
        .start()
        .unwrap();

    // `Up` наступает от инициализации и не ждёт пробу.
    let info = wait_state(&dep, DependencyState::Up).await;
    assert!(
        !info.gating(),
        "после первого Up старт больше не удерживается"
    );
    assert_eq!(info.activity(), DependencyActivity::Completed);
    assert_eq!(info.last_error(), None, "успех не пишет последнюю ошибку");
    assert_eq!(attempts.load(Ordering::SeqCst), 1);

    // Проба выполняется ровно один раз и зонд останавливается.
    settle(40).await;
    assert_eq!(calls.load(Ordering::SeqCst), 1, "ровно одна проба");
    let frozen = calls.load(Ordering::SeqCst);
    settle(60).await;
    assert_eq!(calls.load(Ordering::SeqCst), frozen, "опросов больше нет");
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn once_trial_failure_is_recorded_without_state_change() {
    let mut deps = Dependencies::new("Mod", settings(Duration::from_secs(5)));
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let dep = deps
        .builder("report")
        .probe(CustomProbe::new(move |_| {
            let counted = Arc::clone(&counted);
            async move {
                counted.fetch_add(1, Ordering::SeqCst);
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(false)
            }
        }))
        .init(counting_init(Arc::new(AtomicUsize::new(0))))
        .start()
        .unwrap();

    let info = wait_state(&dep, DependencyState::Up).await;
    assert_eq!(info.state(), DependencyState::Up);
    assert!(!info.gating(), "отказ пробы не удерживает старт");

    // Отказ пробы попадает в последнюю ошибку, состояние остаётся `Up`.
    let info = wait_error(&dep, "neighbor replied that it is not ready").await;
    assert_eq!(info.state(), DependencyState::Up);
    assert!(!info.gating());
    assert_eq!(info.activity(), DependencyActivity::Completed);

    settle(40).await;
    assert_eq!(calls.load(Ordering::SeqCst), 1, "ровно одна проба");
    let frozen = calls.load(Ordering::SeqCst);
    settle(60).await;
    assert_eq!(calls.load(Ordering::SeqCst), frozen, "опросов больше нет");
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn once_trial_error_is_recorded_as_text() {
    let mut deps = Dependencies::new("Mod", settings(Duration::from_secs(5)));
    let dep = deps
        .builder("report")
        .probe(CustomProbe::new(|_| async move {
            Err::<bool, _>("no route to neighbor".into())
        }))
        .init(counting_init(Arc::new(AtomicUsize::new(0))))
        .start()
        .unwrap();

    wait_state(&dep, DependencyState::Up).await;
    let info = wait_error(&dep, "no route to neighbor").await;
    assert_eq!(
        info.state(),
        DependencyState::Up,
        "ошибка не валит состояние"
    );
    assert!(!info.gating());
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn once_trial_timeout_is_recorded() {
    let mut deps = Dependencies::new("Mod", settings(Duration::from_millis(200)));
    let dep = deps
        .builder("report")
        .probe(CustomProbe::new(|_| async move {
            let never: bool = pending().await;
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(never)
        }))
        .init(counting_init(Arc::new(AtomicUsize::new(0))))
        .start()
        .unwrap();

    // Проба не задерживает `Up`.
    let info = wait_state(&dep, DependencyState::Up).await;
    assert_eq!(info.last_error(), None, "проба ещё не завершилась");

    // Предел пробы истекает: предупреждение и текст в последней ошибке.
    let info = wait_error(&dep, "probe trial did not finish within the timeout").await;
    assert_eq!(info.state(), DependencyState::Up);
    assert!(!info.gating());
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn once_trial_failure_can_arrive_before_up() {
    let mut deps = Dependencies::new("Mod", settings(Duration::from_millis(200)));
    let gate = Arc::new(tokio::sync::Notify::new());
    let release = Arc::clone(&gate);
    let dep = deps
        .builder("report")
        .probe(CustomProbe::new(|_| async move {
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(false)
        }))
        .init(Init::once(move || {
            let release = Arc::clone(&release);
            async move {
                release.notified().await;
                Ok(())
            }
        }))
        .start()
        .unwrap();

    // Проба успевает отказаться раньше инициализации; текст не должен потеряться.
    gate.notify_one();
    wait_state(&dep, DependencyState::Up).await;
    settle(10).await;
    let info = wait_error(&dep, "neighbor replied that it is not ready").await;
    assert_eq!(info.state(), DependencyState::Up);
    assert_eq!(
        info.last_error(),
        Some("neighbor replied that it is not ready"),
        "текст отказа пробы сохранён после наступления Up"
    );
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn once_init_gates_until_success() {
    let mut deps = Dependencies::new("Mod", settings(Duration::from_secs(5)));
    let gate = Arc::new(tokio::sync::Notify::new());
    let release = Arc::clone(&gate);
    let dep = deps
        .builder("report")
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
    assert!(info.gating(), "инициализация удерживает старт до успеха");

    gate.notify_one();
    let info = wait_state(&dep, DependencyState::Up).await;
    assert!(!info.gating());
    assert_eq!(info.activity(), DependencyActivity::Completed);
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn once_init_failure_keeps_gating_and_retries() {
    let mut deps = Dependencies::new("Mod", settings(Duration::from_secs(5)));
    let attempts = Arc::new(AtomicUsize::new(0));
    let counts = Arc::clone(&attempts);
    let dep = deps
        .builder("report")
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

    let info = wait_state(&dep, DependencyState::Up).await;
    assert!(!info.gating());
    assert_eq!(info.last_error(), None, "успех очищает последнюю ошибку");
    assert_eq!(attempts.load(Ordering::SeqCst), 3, "повторы через паузу");
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn once_on_each_reconnect_behaves_as_once() {
    let mut deps = Dependencies::new("Mod", settings(Duration::from_secs(5)));
    let attempts = Arc::new(AtomicUsize::new(0));
    let counts = Arc::clone(&attempts);
    let dep = deps
        .builder("report")
        .probe(CustomProbe::new(|_| async move {
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(true)
        }))
        .init(Init::each_reconnect(move || {
            let counts = Arc::clone(&counts);
            async move {
                counts.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        }))
        .start()
        .unwrap();

    let info = wait_state(&dep, DependencyState::Up).await;
    assert!(!info.gating());
    assert_eq!(info.activity(), DependencyActivity::Completed);
    settle(60).await;
    assert_eq!(
        attempts.load(Ordering::SeqCst),
        1,
        "`OnEachReconnect` в режиме `Once` ведёт себя как `Once`"
    );
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn once_probe_only_goes_up_without_waiting() {
    let mut deps = Dependencies::new("Mod", settings(Duration::from_millis(500)));
    let dep = deps
        .builder("report")
        .probe(CustomProbe::new(|_| async move {
            let never: bool = pending().await;
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(never)
        }))
        .start()
        .unwrap();

    // Без инициализации `Up` наступает сразу, проба не влияет ни на что.
    let info = wait_state(&dep, DependencyState::Up).await;
    assert!(!info.gating());
    assert_eq!(info.activity(), DependencyActivity::Completed);
    let info = wait_error(&dep, "probe trial did not finish within the timeout").await;
    assert_eq!(info.state(), DependencyState::Up);
    deps.shutdown().await;
}
