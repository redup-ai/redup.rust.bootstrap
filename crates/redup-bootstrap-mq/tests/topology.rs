//! Применение топологии на живом RabbitMQ.

#![cfg(feature = "testing")]
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

mod support;

use std::time::Duration;

use redup_bootstrap_mq::{MqError, MqExchangeType, MqInit, MqSetup, MqTopology};
use tokio_util::sync::CancellationToken;

use support::Broker;

fn setup(broker: &Broker) -> MqSetup {
    let exchange = broker.name("events");
    let queue = broker.name("notes");
    MqSetup::new()
        .exchange(&exchange, MqExchangeType::Topic)
        .expect("an exchange")
        .queue(&queue, |queue| {
            queue
                .dead_letter()
                .retry(Duration::from_millis(200))
                .argument("x-queue-type", "quorum")
        })
        .expect("a queue")
        .bind(&queue, &exchange, "note.created")
        .expect("a binding")
}

#[tokio::test]
async fn topology_is_declared_idempotently_and_verified() {
    let broker = Broker::new("topology");
    let setup = setup(&broker);
    let config = broker.config();
    let token = CancellationToken::new();

    MqTopology::apply(&config, &setup, MqInit::Declare, &token)
        .await
        .expect("the first declaration");
    MqTopology::apply(&config, &setup, MqInit::Declare, &token)
        .await
        .expect("the repeated declaration");
    MqTopology::apply(&config, &setup, MqInit::Verify, &token)
        .await
        .expect("the verification");

    let missing = MqSetup::new()
        .queue(&broker.name("missing"), |queue| queue)
        .expect("a queue");
    let error = MqTopology::apply(&config, &missing, MqInit::Verify, &token)
        .await
        .expect_err("a missing queue is not verified");
    assert!(matches!(error, MqError::Topology(_)), "{error}");

    MqTopology::apply(&config, &setup, MqInit::None, &token)
        .await
        .expect("the none policy does nothing");

    for queue in [
        broker.name("notes"),
        broker.name("notes.dlq"),
        broker.name("notes.retry"),
        broker.name("missing"),
    ] {
        broker.delete(&queue).await;
    }
}

#[tokio::test]
async fn a_diverged_declaration_is_reported() {
    let broker = Broker::new("diverged");
    let name = broker.name("notes");
    let config = broker.config();
    let token = CancellationToken::new();
    let first = MqSetup::new()
        .queue(&name, |queue| queue.argument("x-max-length", 10i64))
        .expect("a queue");
    MqTopology::apply(&config, &first, MqInit::Declare, &token)
        .await
        .expect("the first declaration");
    let second = MqSetup::new()
        .queue(&name, |queue| queue.argument("x-max-length", 20i64))
        .expect("a queue");
    let error = MqTopology::apply(&config, &second, MqInit::Declare, &token)
        .await
        .expect_err("a diverged declaration is rejected");
    assert!(matches!(error, MqError::Topology(_)), "{error}");
    broker.delete(&name).await;
}
