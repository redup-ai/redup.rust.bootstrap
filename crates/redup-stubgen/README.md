# redup-stubgen

Помощник сборки контрактов gRPC: из proto-файлов пишет сообщения, клиенты и серверы tonic,
таблицу методов, набор дескрипторов, аксессоры маркеров, манифесты инструментов MCP и
JSON-проекцию. Вызывается из `build.rs` службы и заменяет ручную таблицу методов, настройку
сжатия и регистрацию дескрипторов.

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
- Аксессоры полей `[guid]` и `[hash128]`, битовые маски `[flag]`, признак `[dense]`.
- Манифесты `[mcp]`, `[anonymous]`, `[optional-auth]` и `[step-up]` для слоёв MCP и Auth.
- JSON-проекция (`json(true)`) — задел транскодинга.
- Хранение полей `bytes`: `bytes(false)` — `Vec<u8>` (умолчание), `bytes(true)` — `bytes::Bytes`
  без копирования блоба при декодировании; представление на проводе не меняется.

Маркер не на своей сущности, несовместимый с типом, опечатка в теге и конфликт маркеров
аутентификации — ошибка сборки; поле не в `snake_case` и `[mcp]` без комментария —
предупреждения. Исполнительная часть — [`redup-stubgen-runtime`](../redup-stubgen-runtime).
