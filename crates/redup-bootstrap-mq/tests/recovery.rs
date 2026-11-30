//! Восстановление соединения, подписки и переподписка после удаления очереди.

#![cfg(feature = "testing")]
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use redup_bootstrap_mq::{
    MqConsumeOptions, MqError, MqExchangeType, MqInit, MqOutcome, MqSetup, MqTopology,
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

async fn publish_until_delivered(
    stand: &mut support::Stand,
    token: &CancellationToken,
    limit: Duration,
) -> Duration {
    let started = Instant::now();
    loop {
        let result = stand
            .publisher()
            .publish("note.created", b"payload", None, token)
            .await;
        match result {
            Ok(()) => match tokio::time::timeout(limit, stand.deliveries.recv()).await {
                Ok(Some(_)) => return started.elapsed(),
                Ok(None) => panic!("the delivery channel is closed"),
                Err(_) => panic!("the message is not delivered after a successful publication"),
            },
            Err(MqError::Publish(_)) | Err(MqError::NotReady(_)) => {
                if started.elapsed() >= limit {
                    panic!("the connection is not recovered within {limit:?}");
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err(error) => panic!("unexpected error: {error}"),
        }
    }
}

#[tokio::test]
async fn the_connection_recovers_after_the_broker_closes_it() {
    let broker = Broker::new("reconnect");
    let (setup, exchange, queue) = setup(&broker);
    let outcome: Outcome = Arc::new(|_| MqOutcome::Ack);
    let mut stand = stand(
        &broker,
        setup,
        &queue,
        &exchange,
        MqConsumeOptions::default(),
        outcome,
        "  publishTimeout: 2s\n",
    )
    .await;
    let token = CancellationToken::new();
    stand
        .publisher()
        .publish("note.created", b"first", None, &token)
        .await
        .expect("the first publication");
    stand.delivery(Duration::from_secs(10)).await;

    // Статистика management API обновляется раз в несколько секунд: ждём, пока соединение в ней появится.
    let wait = Instant::now();
    let mut closed = 0;
    while closed == 0 && wait.elapsed() < Duration::from_secs(15) {
        closed = broker.close_connections().await;
        if closed == 0 {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
    if closed == 0 {
        eprintln!("the management API does not show the connection: the recovery check is skipped");
        stand.stop().await;
        broker.delete(&queue).await;
        return;
    }
    eprintln!("closed {closed} connection(s) from the broker side");

    let elapsed = publish_until_delivered(&mut stand, &token, Duration::from_secs(20)).await;
    assert!(
        elapsed < Duration::from_secs(20),
        "the connection did not recover in time: {elapsed:?}"
    );
    // Повторная подписка не должна давать вторую копию той же доставки.
    stand.no_delivery(Duration::from_secs(1)).await;

    stand.stop().await;
    broker.delete(&queue).await;
}

#[tokio::test]
async fn a_deleted_queue_is_consumed_again_after_it_is_declared() {
    let broker = Broker::new("queuecancel");
    let (setup, exchange, queue) = setup(&broker);
    let outcome: Outcome = Arc::new(|_| MqOutcome::Ack);
    let mut stand = stand(
        &broker,
        setup.clone(),
        &queue,
        &exchange,
        MqConsumeOptions::default(),
        outcome,
        "  publishTimeout: 2s\n",
    )
    .await;
    let token = CancellationToken::new();
    stand
        .publisher()
        .publish("note.created", b"first", None, &token)
        .await
        .expect("the first publication");
    stand.delivery(Duration::from_secs(10)).await;

    broker.delete(&queue).await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    MqTopology::apply(&stand.config, &setup, MqInit::Declare, &token)
        .await
        .expect("the topology is declared again");

    let elapsed = publish_until_delivered(&mut stand, &token, Duration::from_secs(20)).await;
    assert!(
        elapsed < Duration::from_secs(20),
        "the consumer did not subscribe to the declared queue: {elapsed:?}"
    );

    stand.stop().await;
    broker.delete(&queue).await;
}
