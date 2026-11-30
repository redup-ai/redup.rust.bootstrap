//! Дренаж: текущая доставка не теряется при остановке.

#![cfg(feature = "testing")]
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use redup_bootstrap_mq::{MqConsumeOptions, MqExchangeType, MqOutcome, MqSetup};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use support::{Broker, Outcome, stand_with, wait_messages};

#[tokio::test]
async fn an_in_flight_delivery_is_requeued_at_stop() {
    let broker = Broker::new("drain");
    let exchange = broker.name("events");
    let queue = broker.name("notes");
    let setup = MqSetup::new()
        .exchange(&exchange, MqExchangeType::Topic)
        .expect("an exchange")
        .queue(&queue, |queue| queue)
        .expect("a queue")
        .bind(&queue, &exchange, "note.created")
        .expect("a binding");
    let outcome: Outcome = Arc::new(|_| MqOutcome::Ack);
    let gate = Arc::new(Notify::new());
    let mut stand = stand_with(
        &broker,
        setup,
        &queue,
        &exchange,
        MqConsumeOptions::default(),
        outcome,
        "",
        Some(Arc::clone(&gate)),
        true,
    )
    .await;
    stand
        .publisher()
        .publish("note.created", b"payload", None, &CancellationToken::new())
        .await
        .expect("a publication");
    tokio::time::timeout(Duration::from_secs(10), stand.started.recv())
        .await
        .expect("the handler starts")
        .expect("the handler signal");

    // Обработчик не отдаёт управление: дренаж истекает, доставка возвращается в очередь.
    let started = std::time::Instant::now();
    stand.stop().await;
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "the stop took {:?}",
        started.elapsed()
    );
    wait_messages(&broker, &queue, 1, Duration::from_secs(10)).await;
    gate.notify_waiters();
    broker.delete(&queue).await;
}
