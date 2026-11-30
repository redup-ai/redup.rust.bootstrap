# redup-bootstrap-client

Фабрика клиентов gRPC платформы `redup.rust.bootstrap` и клиенты инфраструктурных
контрактов: `Health`, `Info`, `Metrics`, `Control`. `Control` даёт и диагностику: дамп запросов,
проверку трафика и прохождение запроса. Часть методов возвращает ответ вместе с метаданными —
заголовками и трейлерами, которые транспорт склеивает в один набор.

Канал создаётся фабрикой: она даёт настройки `grpc.client`, продолжает цепочку заголовков
и трассировки, учитывает исходящую нагрузку и записывает неудачи с ограничением частоты.

```rust
let mut health = ctx.clients().health(&address)?;
let status = health.check(&CallContext::root(), "").await?;
```

Сгенерированный контракт подключается той же фабрикой: она даёт канал, сжатие запросов по
размеру сообщения и порогу, крайний срок, заголовки, трассировку и учёт нагрузки.

```rust
let mut storage = ctx.clients().generated(&address, |channel| {
    BlobStorageServiceClient::new(channel)
})?;
let request = Request::new(blob);
let response = storage
    .unary("AddBlob", &context, request, |mut client, request| async move {
        client.add_blob(request).await
    })
    .await?;
```
