//! Регистрация зависимостей: ошибки, уникальность имён, остановка.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::common::{settle, wait_state};
use crate::dependency::{CustomProbe, Dependencies, Init, WatchSettings};
use crate::error::Error;
use crate::watch_mode::WatchMode;
use redup_abstractions::DependencyState;

fn settings() -> WatchSettings {
    WatchSettings::new(
        WatchMode::Full,
        Duration::from_millis(10),
        Duration::from_secs(5),
    )
}

fn counting_init(counter: Arc<AtomicUsize>) -> Init {
    Init::once(move || {
        let counter = Arc::clone(&counter);
        async move {
            counter.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    })
}

/// Раскладывает ошибку регистрации зависимости на части.
fn parts(error: Error) -> (&'static str, String, &'static str) {
    let Error::Dependency {
        module,
        name,
        reason,
    } = error
    else {
        unreachable!("a dependency error is expected")
    };
    (module, name, reason)
}

#[tokio::test(start_paused = true)]
async fn duplicate_name_in_module_is_rejected() {
    let mut deps = Dependencies::new("Mod", settings());
    deps.builder("pg")
        .probe(CustomProbe::new(|_| async move { Ok(true) }))
        .start()
        .unwrap();
    let error = deps
        .builder("pg")
        .probe(CustomProbe::new(|_| async move { Ok(true) }))
        .start()
        .unwrap_err();
    let (module, name, reason) = parts(error);
    assert_eq!(module, "Mod");
    assert_eq!(name, "pg");
    assert_eq!(reason, "is already registered in the module");
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn empty_name_is_rejected() {
    let mut deps = Dependencies::new("Mod", settings());
    let error = deps
        .builder("")
        .probe(CustomProbe::new(|_| async move { Ok(true) }))
        .start()
        .unwrap_err();
    let (_, _, reason) = parts(error);
    assert_eq!(reason, "must not be empty");
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn dependency_without_probe_and_init_is_rejected() {
    let mut deps = Dependencies::new("Mod", settings());
    let error = deps.builder("pg").start().unwrap_err();
    let (module, name, reason) = parts(error);
    assert_eq!(module, "Mod");
    assert_eq!(name, "pg");
    assert_eq!(reason, "has neither a probe nor an initialization");
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn names_are_scoped_to_module() {
    let mut first = Dependencies::new("ModuleA", settings());
    let mut second = Dependencies::new("ModuleB", settings());
    let a = first
        .builder("pg")
        .probe(CustomProbe::new(|_| async move { Ok(true) }))
        .start()
        .unwrap();
    // Повтор имени в том же модуле запрещён...
    assert!(first.builder("pg").start().is_err());
    // ...а в другом модуле легален.
    let b = second
        .builder("pg")
        .probe(CustomProbe::new(|_| async move { Ok(true) }))
        .start()
        .unwrap();
    assert_eq!(a.module(), "ModuleA");
    assert_eq!(b.module(), "ModuleB");
    assert!(!a.is_same(&b));
    first.shutdown().await;
    second.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn shutdown_stops_tasks_and_is_repeatable() {
    let mut deps = Dependencies::new("Mod", settings());
    let first_calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&first_calls);
    deps.builder("pg")
        .probe(CustomProbe::new(move |_| {
            let counted = Arc::clone(&counted);
            async move {
                counted.fetch_add(1, Ordering::SeqCst);
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(false)
            }
        }))
        .start()
        .unwrap();
    let attempts = Arc::new(AtomicUsize::new(0));
    let dep = deps
        .builder("migrate")
        .init(counting_init(Arc::clone(&attempts)))
        .start()
        .unwrap();
    wait_state(&dep, DependencyState::Up).await;

    deps.shutdown().await;
    let frozen = first_calls.load(Ordering::SeqCst);
    settle(60).await;
    assert_eq!(
        first_calls.load(Ordering::SeqCst),
        frozen,
        "зонд остановлен при остановке модуля"
    );

    // Повторный вызов безопасен.
    deps.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn registration_publishes_pending_with_gating() {
    let mut deps = Dependencies::new("Mod", settings());
    let dep = deps
        .builder("pg")
        .probe(CustomProbe::new(|_| async move {
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(true)
        }))
        .start()
        .unwrap();
    let info = dep.info();
    assert_eq!(info.state(), DependencyState::Pending);
    assert!(info.gating());
    assert_eq!(info.last_error(), None);
    deps.shutdown().await;
}
