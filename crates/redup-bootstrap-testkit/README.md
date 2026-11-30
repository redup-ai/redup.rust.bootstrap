# redup-bootstrap-testkit

Инструменты проверки служб платформы `redup.rust.bootstrap`: тестовый инстанс и подмены.

## Тестовый инстанс

Собирает и запускает платформу в процессе проверки на свободных портах. Конфигурация задаётся
строкой `config.yaml`; каталог и запись файла берёт на себя обвязка.

```rust
let mut test = TestInstance::builder(config)?.build();
test.start().await?;
let address = test.grpc_address().expect("the gRPC listener");
// ...
test.stop().await;
```

Модули добавляются так же, как в сборке службы: `add::<M>(args)` и `optional::<M>(args)`.
Адреса слушателей — `address()` и `grpc_address()`; готовый инстанс — `instance()`.

## Подмены

- `FakeServer` — настоящий gRPC-сервер на свободном порту с любыми сгенерированными службами.
  `FakeServer::builder().service(service).start().await?` даёт адрес и остановку `shutdown()`.
- `SwitchableProbe` — зонд зависимости, доступность которого переключает проверка:
  `SwitchableProbe::new(true)` возвращает зонд и ручку `ProbeSwitch::set(bool)`.

Подмены ставятся в тестовый инстанс вместо живого соседа и не требуют сети за пределами петли.
