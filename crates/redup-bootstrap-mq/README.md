# redup-bootstrap-mq
RabbitMQ как зависимость службы: топология кодом, публикация с подтверждениями и потребление.

## Подключение

```rust
let setup = MqSetup::new()
    .exchange("events", MqExchangeType::Topic)?
    .queue("notes", |queue| queue.dead_letter().retry(Duration::from_secs(5)))?
    .bind("notes", "events", "note.created")?;

let mq = builder.optional::<MqModule>(setup).await?;
```

`optional` включает модуль при наличии секции `mq`; `add` делает её обязательной. Модуль владеет
соединением и зависимостью `rabbitmq:{vhost}`; прикладной модуль получает `Link<MqModule>`,
регистрирует потребителей и публикаторов и отслеживает `mq.dependency()` как критическую.
Секция `mq`: `host`, `port`, `virtualHost`, `username`, обязательный `password`, `tls`,
`connectionName`, `heartbeat`, `connectTimeout`, `recoveryInterval`, `init` (`declare`/`verify`/
`none`), `watch`, `initTimeout`, `publishTimeout`.
## Топология и потребление

Очереди и exchange'и всегда durable, не exclusive и не auto-delete. Производные очереди:
`{queue}.dlq` (dead-letter) и `{queue}.retry` (TTL и возврат в основную). `verify` проверяет
существование, `none` не трогает топологию. `MqTopology::apply` — единственный путь применения.

Обработчик получает `MqDelivery` и возвращает `MqOutcome`: `Ack`, `Retry` (копия в retry-очередь
с `x-attempt + 1`, оригинал подтверждается), `Requeue` или `Reject` (в DLQ). Без retry-очереди
`Retry` вырождается: первая неудача — возврат, повторная доставка — отказ.

Публикатор включает подтверждения и `mandatory`; отказ (`Unrouted`, `Nacked`, `Timeout`) —
ошибка `MqError::Publish`, `confirms(false)` — fire-and-forget. Восстановление выполняет клиент
AMQP; после `basic.cancel` и ошибки канала пакет переподписывается. При остановке текущие
доставки доработываются, не успевшие возвращаются в очередь — сообщение не теряется.
## Метрики и тесты

`{служба}_mq_consumed{queue,outcome}`, `_mq_handle_duration_seconds`, `_mq_inflight`,
`_mq_published{exchange,result}`, `_mq_publish_duration_seconds`, `_mq_connection_recoveries`,
`_mq_consumer_restarts`, `_mq_blocked`, `_mq_probe_failures`. Возможность `testing` даёт
`MqTestBroker`; проверки идут на живом RabbitMQ 4.
