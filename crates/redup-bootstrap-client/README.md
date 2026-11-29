# redup-bootstrap-client

Фабрика клиентов gRPC платформы `redup.rust.bootstrap` и клиенты инфраструктурных
контрактов: `Health`, `Info`, `Metrics`, `Control`.

Канал создаётся фабрикой: она даёт настройки `grpc.client`, продолжает цепочку заголовков
и трассировки, учитывает исходящую нагрузку и записывает неудачи с ограничением частоты.

```rust
let mut health = ctx.clients().health(&address)?;
let status = health.check(&CallContext::root(), "").await?;
```
