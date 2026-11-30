//! Повторы через `{queue}.retry` и dead-letter-очередь на живом RabbitMQ.

#![cfg(feature = "testing")]
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use lapin::options::BasicGetOptions;
use lapin::types::AMQPValue;
use redup_bootstrap_mq::{MqConsumeOptions, MqExchangeType, MqHeaderNames, MqOutcome, MqSetup};
use tokio_util::sync::CancellationToken;

use support::{Broker, Outcome, short, stand, wait_messages};

#[tokio::test]
async fn a_retried_message_returns_with_its_origin_and_reaches_the_dead_letter_queue() {
    let broker = Broker::new("retry");
    let exchange = broker.name("events");
    let queue = broker.name("work");
    let retry_queue = format!("{queue}.retry");
    let dead_letter = format!("{queue}.dlq");
    let setup = MqSetup::new()
        .exchange(&exchange, MqExchangeType::Topic)
        .expect("an exchange")
        .queue(&queue, |queue| {
            queue.dead_letter().retry(Duration::from_millis(200))
        })
        .expect("a queue")
        .bind(&queue, &exchange, "work.created")
        .expect("a binding");
    let outcome: Outcome = Arc::new(|_| MqOutcome::Retry);
    let mut stand = stand(
        &broker,
        setup,
        &queue,
        &exchange,
        MqConsumeOptions::default().max_attempts(2),
        outcome,
        "",
    )
    .await;
    stand
        .publisher()
        .publish("work.created", b"payload", None, &CancellationToken::new())
        .await
        .expect("a publication");

    let first = stand.delivery(Duration::from_secs(10)).await;
    assert_eq!(first.attempt(), 1);
    assert_eq!(first.exchange(), exchange);
    assert_eq!(first.routing_key(), "work.created");

    let second = stand.delivery(Duration::from_secs(10)).await;
    assert_eq!(second.attempt(), 2);
    assert_eq!(second.exchange(), exchange);
    assert_eq!(second.routing_key(), "work.created");
    assert_eq!(second.body(), b"payload");

    wait_messages(&broker, &dead_letter, 1, Duration::from_secs(10)).await;
    let channel = broker.channel().await;
    let message = channel
        .basic_get(short(&dead_letter), BasicGetOptions { no_ack: true })
        .await
        .expect("a dead-letter get")
        .expect("a dead-letter message");
    assert_eq!(message.delivery.data, b"payload");
    let attempt = message
        .delivery
        .properties
        .headers()
        .as_ref()
        .and_then(|headers| {
            headers
                .inner()
                .iter()
                .find(|(name, _)| name.as_str() == MqHeaderNames::ATTEMPT)
                .and_then(|(_, value)| match value {
                    AMQPValue::LongLongInt(value) => Some(*value),
                    AMQPValue::LongInt(value) => Some(i64::from(*value)),
                    _ => None,
                })
        });
    assert_eq!(attempt, Some(2));
    assert_eq!(broker.message_count(&retry_queue).await, 0);

    stand.stop().await;
    for queue in [queue, retry_queue, dead_letter] {
        broker.delete(&queue).await;
    }
}
