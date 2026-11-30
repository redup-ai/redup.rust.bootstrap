//! Публикация и потребление на живом RabbitMQ.

#![cfg(feature = "testing")]
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use redup_bootstrap_mq::{
    MqConsumeOptions, MqError, MqExchangeType, MqMessage, MqOutcome, MqPublishFailure, MqSetup,
};
use tokio_util::sync::CancellationToken;

use support::{Broker, Outcome, stand};

fn setup(broker: &Broker) -> (MqSetup, String, String) {
    let exchange = broker.name("events");
    let queue = broker.name("notes");
    let setup = MqSetup::new()
        .exchange(&exchange, MqExchangeType::Topic)
        .expect("an exchange")
        .queue(&queue, |queue| queue)
        .expect("a queue")
        .bind(&queue, &exchange, "note.created")
        .expect("a binding");
    (setup, exchange, queue)
}

#[tokio::test]
async fn a_message_travels_with_properties_headers_and_context() {
    let broker = Broker::new("roundtrip");
    let (setup, exchange, queue) = setup(&broker);
    let outcome: Outcome = Arc::new(|_| MqOutcome::Ack);
    let mut stand = stand(
        &broker,
        setup,
        &queue,
        &exchange,
        MqConsumeOptions::default(),
        outcome,
        "",
    )
    .await;
    let correlation = uuid::Uuid::new_v4().to_string();
    let message = MqMessage::new()
        .correlation_id(&correlation)
        .header("x-request-id", "request-1")
        .kind("note");
    stand
        .publisher()
        .publish(
            "note.created",
            b"payload",
            Some(&message),
            &CancellationToken::new(),
        )
        .await
        .expect("a publication");

    let delivery = stand.delivery(Duration::from_secs(10)).await;
    assert_eq!(delivery.body(), b"payload");
    assert_eq!(delivery.exchange(), exchange);
    assert_eq!(delivery.routing_key(), "note.created");
    assert_eq!(delivery.attempt(), 1);
    assert!(!delivery.redelivered());
    assert_eq!(
        delivery.properties().correlation_id(),
        Some(correlation.as_str())
    );
    assert_eq!(delivery.properties().kind(), Some("note"));
    assert_eq!(
        delivery
            .headers()
            .get_string("x-request-id")
            .expect("a header"),
        Some("request-1".to_owned())
    );
    assert_eq!(delivery.context().correlation_id(), correlation);
    assert!(delivery.context().transit().get("x-request-id").is_some());

    stand.stop().await;
    broker.delete(&queue).await;
}

#[tokio::test]
async fn an_unrouted_publication_is_an_error_unless_confirms_are_off() {
    let broker = Broker::new("unrouted");
    let (setup, exchange, queue) = setup(&broker);
    let outcome: Outcome = Arc::new(|_| MqOutcome::Ack);
    let stand = stand(
        &broker,
        setup,
        &queue,
        &exchange,
        MqConsumeOptions::default(),
        outcome,
        "",
    )
    .await;
    let error = stand
        .publisher()
        .publish("missing.key", b"payload", None, &CancellationToken::new())
        .await
        .expect_err("an unrouted publication is rejected");
    match error {
        MqError::Publish(error) => {
            assert_eq!(error.failure(), MqPublishFailure::Unrouted);
            assert_eq!(error.exchange(), exchange);
            assert_eq!(error.routing_key(), "missing.key");
        }
        other => panic!("unexpected error: {other}"),
    }

    stand
        .publisher_unconfirmed()
        .publish("missing.key", b"payload", None, &CancellationToken::new())
        .await
        .expect("fire-and-forget does not wait for a route");

    stand.stop().await;
    broker.delete(&queue).await;
}
