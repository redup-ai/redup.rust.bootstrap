# redup.rust.bootstrap
Платформа для микросервисов и утилит на Rust: типизированная конфигурация, контракты gRPC из proto,
запуск и жизненный цикл службы, наблюдаемость, командная строка.

Из коробки служба получает проверку состояния, журнал, метрики, трассировку, сведения об инстансе
и управление через утилиту `bt`.

## Состав

| Слой | Крейты |
|---|---|
| Примитивы | `redup-primitives`, `redup-abstractions`, `redup-config`, `redup-config-derive` |
| Кодогенерация | `redup-stubgen`, `redup-stubgen-runtime` |
| Командная строка | `redup-cliar`, `redup-cliar-mcp` |
| Транспорт | `redup-bootstrap-grpc`, `redup-bootstrap-client`, `redup-bootstrap-rest` |
| Ядро | `redup-bootstrap` |
| Интеграции | `redup-bootstrap-auth`, `redup-bootstrap-mcp`, `redup-bootstrap-sql`, `redup-bootstrap-mq` |
| Инструменты | `redup-bootstrap-testkit`, `redup-bootstrap-cli` (утилита `bt`) |

Зависимости идут только сверху вниз: интеграции зависят от ядра, ядро от транспорта, транспорт
от примитивов.

## Документация

| Документ | О чём |
|---|---|
| [Архитектура](docs/architecture.md) | Как устроена платформа и почему так |
| [Принципы и конвенции](docs/conventions.md) | По каким правилам пишется код, контракты и документация |
| [Аллокатор](docs/allocator.md) | Системный glibc и mimalloc: выбор при сборке службы |
| [Контракты](proto/README.md) | Службы `Info`, `Control`, `Metrics`, `Health` |
| [Эталоны](contracts/README.md) | Внешние форматы: журнал, метрики, тело ошибки |
| [redup-primitives](crates/redup-primitives/README.md) | Адрес службы, размер, длительность, момент времени, отпечаток, запись для человека |
| [redup-config](crates/redup-config/README.md) | Типизированная конфигурация: чтение, строгость, проверка, выгрузка с комментариями |
| [redup-config-derive](crates/redup-config-derive/README.md) | Макрос `Config`: имена и описания полей из кода |
| [redup-abstractions](crates/redup-abstractions/README.md) | Здоровье модуля, зависимость от соседа, зонд |
| [redup-stubgen](crates/redup-stubgen/README.md) | Кодогенерация контрактов из proto: маркеры, манифесты, дескрипторы |
| [redup-stubgen-runtime](crates/redup-stubgen-runtime/README.md) | Типы сгенерированного кода: идентификаторы, отпечатки, маски, манифесты |
| [redup-cliar](crates/redup-cliar/README.md) | Каркас утилит: команды, аргументы, журнал, коды выхода |
| [redup-cliar-mcp](crates/redup-cliar-mcp/README.md) | Режим MCP: команды утилиты как инструменты для моделей |
| [redup-bootstrap-grpc](crates/redup-bootstrap-grpc/README.md) | Сервер gRPC: путь запроса, контракт ошибки, инфраструктурные службы |
| [redup-bootstrap-client](crates/redup-bootstrap-client/README.md) | Фабрика клиентов и клиенты инфраструктурных служб |
| [redup-bootstrap-rest](crates/redup-bootstrap-rest/README.md) | Вызов методов gRPC по HTTP и спецификация OpenAPI |
| [redup-bootstrap](crates/redup-bootstrap/README.md) | Инстанс службы: модули, жизненный цикл, пробы |
| [redup-bootstrap-auth](crates/redup-bootstrap-auth/README.md) | JWT/OIDC: поверхности, режимы, кэш ключей, принципал, step-up |
| [redup-bootstrap-mcp](crates/redup-bootstrap-mcp/README.md) | Шлюз MCP: инструменты из методов gRPC, группы, безопасные ошибки, метрики |
| [redup-bootstrap-sql](crates/redup-bootstrap-sql/README.md) | PostgreSQL: пул, зависимость, нумерованные миграции под advisory-локом, метрики |
| [redup-bootstrap-mq](crates/redup-bootstrap-mq/README.md) | RabbitMQ: топология, исходы доставки, подтверждения, восстановление, дренаж |
| [redup-bootstrap-testkit](crates/redup-bootstrap-testkit/README.md) | Тестовый инстанс и подмены для тестов служб |
| [redup-bootstrap-cli](crates/redup-bootstrap-cli/README.md) | Утилита `bt`: диагностика и управление службами |

Документация написана на русском языке, сообщения журнала и ошибок — на английском.

## Разработка

Нужен Rust 1.98 или новее.

```sh
cargo build --workspace          # сборка
cargo fmt --all --check          # форматирование
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace           # тесты
cargo doc --workspace --no-deps  # документация API
scripts/check-repo.sh            # формулировки, ссылки и объём документации
```

Работа идёт в ветке `dev`, релизы выходят из `master`.

## Лицензия

[MIT](LICENSE)
---

*English.* redup.rust.bootstrap is a platform for microservices and command-line tools in Rust: typed configuration, gRPC contracts from proto, service lifetime and health, observability. The crates are published on crates.io. Documentation is written in Russian. MIT license.
