//! Сценарные тесты инфраструктурных проб на настоящем сокете и требования остановки.

mod common;

use std::error::Error;
use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;

use common::{Behaviour, Events};
use redup_abstractions::Phase;
use redup_bootstrap::{Instance, State};

type TestResult<T> = std::result::Result<T, Box<dyn Error>>;

const OFF: &str = "bootstrap:\n  rest: ~\n";
const LISTENER: &str = "bootstrap:\n  rest:\n    host: 127.0.0.1\n    port: 0\n";

/// Запущенный инстанс с одним модулем `Alpha`, который сообщает фазу `phase`, и адрес слушателя.
async fn listening(
    events: &Events,
    phase: Phase,
) -> TestResult<(Instance, Arc<Behaviour>, SocketAddr)> {
    let behaviour = Arc::new(Behaviour::new(events).with_health(phase));
    let (_directory, source) = Events::source(LISTENER)?;
    let mut instance = Events::assemble(&source, &[(0, Arc::clone(&behaviour))]).await?;
    instance.start().await?;
    let address = instance.address().ok_or("the listener is not started")?;
    Ok((instance, behaviour, address))
}

#[tokio::test]
async fn probes_answer_over_http() -> TestResult<()> {
    let events = Events::default();
    let (mut instance, _behaviour, address) = listening(&events, Phase::Serving).await?;

    for path in [
        "/readyz",
        "/health",
        "/healthz",
        "/readyz/Alpha",
        "/livez",
        "/livez/Alpha",
    ] {
        let reply = common::get(address, path).await?;
        assert_eq!(
            (reply.status, reply.body.as_str()),
            (200, "Success"),
            "{path}"
        );
        assert_eq!(reply.content_type, "text/plain; charset=utf-8", "{path}");
    }
    for path in ["/readyz/Nobody", "/livez/Nobody"] {
        let reply = common::get(address, path).await?;
        assert_eq!(
            (reply.status, reply.body.as_str()),
            (404, "Not found"),
            "{path}"
        );
    }

    instance.stop().await;
    Ok(())
}

#[tokio::test]
async fn probes_follow_module_phases() -> TestResult<()> {
    let events = Events::default();
    let (mut instance, behaviour, address) = listening(&events, Phase::Starting).await?;
    let reply = common::get(address, "/readyz").await?;
    assert_eq!((reply.status, reply.body.as_str()), (503, "Failed"));
    let reply = common::get(address, "/livez").await?;
    assert_eq!(reply.status, 200, "Starting is not a reason to restart");

    behaviour.set_phase(Phase::NotServing);
    let reply = common::get(address, "/readyz/Alpha").await?;
    assert_eq!((reply.status, reply.body.as_str()), (503, "Failed"));
    let reply = common::get(address, "/livez/Alpha").await?;
    assert_eq!(reply.status, 200, "NotServing is not a reason to restart");

    behaviour.set_phase(Phase::Failed);
    for path in ["/readyz", "/livez", "/livez/Alpha"] {
        let reply = common::get(address, path).await?;
        assert_eq!(
            (reply.status, reply.body.as_str()),
            (503, "Failed"),
            "{path}"
        );
    }

    instance.stop().await;
    Ok(())
}

#[tokio::test]
async fn listener_is_off_without_the_section() -> TestResult<()> {
    let events = Events::default();
    let (_directory, source) = Events::source(OFF)?;
    let mut instance = Events::assemble(&source, &[(0, Arc::new(Behaviour::new(&events)))]).await?;

    instance.start().await?;

    assert!(instance.address().is_none());
    Ok(())
}

#[tokio::test]
async fn busy_port_fails_the_start() -> TestResult<()> {
    let events = Events::default();
    let occupied = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = occupied.local_addr()?.port();
    let (_directory, source) = Events::source(&format!(
        "bootstrap:\n  rest:\n    host: 127.0.0.1\n    port: {port}\n"
    ))?;
    let mut instance = Events::assemble(&source, &[(0, Arc::new(Behaviour::new(&events)))]).await?;

    let error = instance
        .start()
        .await
        .err()
        .ok_or("the listener was started")?;

    let text = error.to_string();
    assert!(
        text.starts_with(&format!("listener '127.0.0.1:{port}' failed to start")),
        "{text}"
    );
    assert_eq!(instance.state(), State::Failed);
    assert!(common::has(&events.get(), "Alpha: stop (token cancelled)"));
    Ok(())
}

#[tokio::test]
async fn stopper_stops_the_running_instance() -> TestResult<()> {
    let (_directory, source) = Events::source(OFF)?;
    let instance = Events::assemble(&source, &[]).await?;
    let stopper = instance.stopper();
    let running = tokio::spawn(instance.run());
    tokio::task::yield_now().await;

    assert!(stopper.stop("scenario"));
    assert!(!stopper.stop("a later request changes nothing"));

    let code = running.await?;
    assert_eq!(code, ExitCode::SUCCESS);
    Ok(())
}

#[tokio::test]
async fn failed_start_exits_with_code_one() -> TestResult<()> {
    let events = Events::default();
    let (_directory, source) = Events::source(OFF)?;
    let instance = Events::assemble(
        &source,
        &[(0, Arc::new(Behaviour::new(&events).failing_start()))],
    )
    .await?;

    let code = instance.run().await;

    assert_eq!(code, ExitCode::from(1));
    Ok(())
}

#[tokio::test]
async fn empty_instance_is_ready_and_stops() -> TestResult<()> {
    let (_directory, source) = Events::source(OFF)?;
    let mut instance = Events::assemble(&source, &[]).await?;
    instance.start().await?;

    let snapshot = instance.snapshot();
    assert_eq!(snapshot.readiness(), Phase::Serving);
    assert_eq!(snapshot.liveness(), Phase::Serving);

    instance.stop().await;

    assert_eq!(instance.snapshot().readiness(), Phase::NotServing);
    assert_eq!(instance.state(), State::Stopped);
    Ok(())
}
