# redup-stubgen

Помощник сборки контрактов gRPC: из proto-файлов пишет сообщения, клиенты и серверы tonic,
таблицу методов, набор дескрипторов, аксессоры маркеров, манифесты инструментов MCP и
JSON-проекцию; заменяет ручную таблицу методов, настройку сжатия и регистрацию дескрипторов.

```rust
fn main() {
    redup_stubgen::Config::new()
        .files(["proto/trial.proto"])
        .includes(["proto"])
        .grpc_crate("redup_bootstrap::grpc")
        .run()
        .expect("the contracts are generated");
}
```

Служба включает один сгенерированный модуль:

```rust
pub mod contracts {
    #![allow(missing_docs, unreachable_pub, clippy::all, non_upper_case_globals)]
    include!(concat!(env!("OUT_DIR"), "/contracts.rs"));
}
```

## Что получается

- Модули пакетов, сообщения, клиенты и серверы tonic; набор дескрипторов для отражения.
- Реализации `GrpcService`: таблица методов, сжатие и регистрация дескрипторов.
- Реализации `CompressionClient` для клиентов: приём gzip всегда, сжатие запросов по настройке.
- Аксессоры полей `[guid]` и `[hash128]`, битовые маски `[flag]`, признак `[dense]`.
- Манифесты `[mcp]`, `[anonymous]`, `[optional-auth]` и `[step-up]` для слоёв MCP и Auth.
- JSON-проекция (`json(true)`) — задел транскодинга.
- Хранение полей `bytes`: `bytes(false)` — `Vec<u8>` (умолчание), `bytes(true)` — `bytes::Bytes`.
- Известные типы `google.protobuf` (`well_known_types(true)`): генерируются локально в модуле `google::protobuf`, обёртки в сигнатурах RPC (`BoolValue` и другие) остаются сообщениями, а не некомпилируемым `super::bool`; режим действует на весь вызов `Config`, без него такой метод — ошибка SG0113.

Маркер не на своей сущности, несовместимый с типом, опечатка и конфликт auth — ошибка
сборки; поле не в `snake_case` и `[mcp]` без комментария — предупреждения; `google/api`
встроены. Исполнительная часть — [`redup-stubgen-runtime`](../redup-stubgen-runtime).
