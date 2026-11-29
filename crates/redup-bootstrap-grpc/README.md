# redup-bootstrap-grpc

Сервер gRPC платформы `redup.rust.bootstrap`: контракты `redup.bootstrap.v1` и
`grpc.health.v1`, контекст вызова и заголовки, контракт ошибки `google.rpc.Status`, сжатие,
инфраструктурные службы и отражение.

Контракты и таблица методов создаются сборкой из `proto/`. Служба модуля привязывается к
общему серверу ручкой `Context::grpc()`; границу запроса — отрезок трассировки, нагрузку,
метрики и крайние сроки — ставит ядро `redup-bootstrap`.

```rust
let grpc = ctx.grpc();
grpc.bind(TrialServer::new(TrialService))?;
```
