//! Клетки `CustomProbe`, отказ зонда и паника цикла.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::future::pending;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::common::{SelfStoppingProbe, TestProbe, settle, wait_error, wait_state};
use crate::dependency::{CustomProbe, Dependencies, WatchSettings};
use crate::watch_mode::WatchMode;
use redup_abstractions::DependencyState;

/// Настройки наблюдения для тестов: пауза 100 мс, предел задаётся отдельно.
fn settings(timeout: Duration) -> WatchSettings {
    WatchSettings::new(WatchMode::Full, Duration::from_millis(100), timeout)
}

#[tokio::test(start_paused = true)]
async fn custom_probe_true_is_up() {
    let mut deps = Dependencies::new("Mod", settings(Duration::from_secs(5)));
    let dep = deps
        .builder("pg")
        .probe(CustomProbe::new(|_| async move {
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(true)
        }))
        .start()
        .unwrap();
    let info = wait_state(&dep, DependencyState::Up).await;
    assert_eq!(info.state(), DependencyState::Up);
    assert_eq!(info.last_error(), None);
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn custom_probe_false_is_down_with_fixed_text() {
    let mut deps = Dependencies::new("Mod", settings(Duration::from_secs(5)));
    let mode = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let answer = Arc::clone(&mode);
    let dep = deps
        .builder("pg")
        .probe(CustomProbe::new(move |_| {
            let answer = Arc::clone(&answer);
            async move {
                match answer.load(std::sync::atomic::Ordering::SeqCst) {
                    0 => Ok::<_, Box<dyn std::error::Error + Send + Sync>>(true),
                    _ => Ok(false),
                }
            }
        }))
        .start()
        .unwrap();

    wait_state(&dep, DependencyState::Up).await;
    mode.store(1, std::sync::atomic::Ordering::SeqCst);
    let info = wait_error(&dep, "neighbor replied that it is not ready").await;
    assert_eq!(info.state(), DependencyState::Down);
    assert_eq!(
        info.last_error(),
        Some("neighbor replied that it is not ready")
    );
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn custom_probe_error_is_down_with_error_text() {
    let mut deps = Dependencies::new("Mod", settings(Duration::from_secs(5)));
    let mode = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let answer = Arc::clone(&mode);
    let dep = deps
        .builder("pg")
        .probe(CustomProbe::new(move |_| {
            let answer = Arc::clone(&answer);
            async move {
                match answer.load(std::sync::atomic::Ordering::SeqCst) {
                    0 => Ok::<_, Box<dyn std::error::Error + Send + Sync>>(true),
                    _ => Err("connection refused".into()),
                }
            }
        }))
        .start()
        .unwrap();

    wait_state(&dep, DependencyState::Up).await;
    mode.store(1, std::sync::atomic::Ordering::SeqCst);
    let info = wait_error(&dep, "connection refused").await;
    assert_eq!(info.state(), DependencyState::Down);
    assert_eq!(info.last_error(), Some("connection refused"));
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn custom_probe_timeout_is_down_with_limit_text() {
    let mut deps = Dependencies::new("Mod", settings(Duration::from_millis(200)));
    let mode = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let answer = Arc::clone(&mode);
    let dep = deps
        .builder("pg")
        .probe(CustomProbe::new(move |_| {
            let answer = Arc::clone(&answer);
            async move {
                if answer.load(std::sync::atomic::Ordering::SeqCst) == 0 {
                    Ok::<_, Box<dyn std::error::Error + Send + Sync>>(true)
                } else {
                    let never: bool = pending().await;
                    Ok(never)
                }
            }
        }))
        .start()
        .unwrap();

    wait_state(&dep, DependencyState::Up).await;
    mode.store(1, std::sync::atomic::Ordering::SeqCst);
    let info = wait_error(&dep, "check did not finish within the timeout").await;
    assert_eq!(info.state(), DependencyState::Down);
    assert_eq!(
        info.last_error(),
        Some("check did not finish within the timeout")
    );
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn custom_probe_checks_immediately_then_with_pause() {
    let mut deps = Dependencies::new("Mod", settings(Duration::from_secs(30)));
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let _dep = deps
        .builder("pg")
        .probe(CustomProbe::new(move |_| {
            let counted = Arc::clone(&counted);
            async move {
                counted.fetch_add(1, Ordering::SeqCst);
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(false)
            }
        }))
        .start()
        .unwrap();

    settle(10).await;
    assert_eq!(calls.load(Ordering::SeqCst), 1, "первая проверка сразу");

    // Середина паузы: новых проверок нет.
    tokio::time::advance(Duration::from_millis(50)).await;
    settle(5).await;
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // Пауза истекла: ровно одна новая проверка.
    tokio::time::advance(Duration::from_millis(100)).await;
    settle(10).await;
    assert_eq!(calls.load(Ordering::SeqCst), 2, "проверка после паузы");

    tokio::time::advance(Duration::from_millis(100)).await;
    settle(10).await;
    assert_eq!(calls.load(Ordering::SeqCst), 3, "ритм сохраняется");
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn custom_probe_stops_on_shutdown() {
    let mut deps = Dependencies::new("Mod", settings(Duration::from_secs(30)));
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let _dep = deps
        .builder("pg")
        .probe(CustomProbe::new(move |_| {
            let counted = Arc::clone(&counted);
            async move {
                counted.fetch_add(1, Ordering::SeqCst);
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(false)
            }
        }))
        .start()
        .unwrap();

    settle(10).await;
    assert!(
        calls.load(Ordering::SeqCst) >= 1,
        "проверки идут до остановки"
    );
    deps.shutdown().await;
    let frozen = calls.load(Ordering::SeqCst);
    settle(60).await;
    assert_eq!(
        calls.load(Ordering::SeqCst),
        frozen,
        "после остановки проверок нет"
    );
}

#[tokio::test(start_paused = true)]
async fn probe_that_finishes_by_itself_is_lost() {
    let mut deps = Dependencies::new("Mod", settings(Duration::from_secs(5)));
    let dep = deps.builder("pg").probe(SelfStoppingProbe).start().unwrap();

    // Зонд закончился без отмены своего токена: состояние `Down`, а не застывший `Pending`.
    let info = wait_error(&dep, "probe stopped unexpectedly").await;
    assert_eq!(info.state(), DependencyState::Down);
    settle(20).await;
    assert_eq!(dep.state(), DependencyState::Down);
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn live_probe_death_does_not_leave_up() {
    let mut deps = Dependencies::new("Mod", settings(Duration::from_secs(5)));
    let probe = TestProbe::new();
    let dep = deps.builder("pg").probe(probe.clone()).start().unwrap();

    probe.up();
    wait_state(&dep, DependencyState::Up).await;

    // Живой зонд закончился сам: вечного `Up` не остаётся.
    probe.kill();
    let info = wait_error(&dep, "probe stopped unexpectedly").await;
    assert_eq!(info.state(), DependencyState::Down);
    deps.shutdown().await;
}

// Здесь паника — сам предмет теста.
#[allow(clippy::panic)]
#[tokio::test(start_paused = true)]
async fn loop_panic_becomes_down() {
    let mut deps = Dependencies::new("Mod", settings(Duration::from_secs(5)));
    let dep = deps
        .builder("migrate")
        .init(crate::dependency::Init::once(|| async move {
            std::panic::panic_any("boom in init");
        }))
        .start()
        .unwrap();

    // Цикл погиб по панике: состояние `Down` с текстом ошибки, а не застывший `Initializing`.
    let info = wait_error(&dep, "boom in init").await;
    assert_eq!(info.state(), DependencyState::Down);
    settle(20).await;
    assert_eq!(dep.state(), DependencyState::Down);
    deps.shutdown().await;
}
