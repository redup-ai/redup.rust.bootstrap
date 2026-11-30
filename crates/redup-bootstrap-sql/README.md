# redup-bootstrap-sql

PostgreSQL как зависимость службы: пул `sqlx`, нумерованные миграции схемы и наблюдаемость.

## Подключение

```rust
static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

let sql = builder
    .optional::<SqlModule>(SqlSetup::new().migrations(&MIGRATOR))
    .await?;
```

`optional` включает модуль при наличии секции `sql`; `add` делает её обязательной. Модуль владеет
пулом и зависимостью `postgres:{database}`; прикладной модуль получает `Link<SqlModule>`, читает
`sql.pool()` и отслеживает `sql.dependency()` как критическую.

## Секция `sql`

`host` `postgres`, `port` 5432, `database` и `password` обязательны, `username` `postgres`,
`schema` (пусто — `public`), `maintenanceDatabase` `postgres`, `ensureDatabase` `true`,
`maxPoolSize` 16, `connectTimeout` 15s, `commandTimeout` 30s, `init` `once`, `watch` (режим
наблюдения инстанса), `initTimeout` 10m, `scriptTimeout` 5m, `sslMode` `prefer`, `options` —
дополнительные параметры сессии, применяются последними.

## Накат

`SqlSchema::apply` — единственный путь: создаёт базу при `ensureDatabase`, берёт advisory-лок
`0x5244_5351_0001` (`SqlSetup::lock_key`), создаёт схему, применяет миграции `sqlx` и пишет их
в `_sqlx_migrations` (в схеме службы, если она задана). `init: once` накатывает при старте,
`onEachReconnect` — при каждом восстановлении, `none` — не трогает схему; отсутствие базы
считается успехом пробы до первого наката (`once`) или всегда (`onEachReconnect`). Ту же функцию
вызывает команда ручного наката утилиты службы: `SqlSchema::apply(&config, &setup, &token)`.

## Метрики и тесты

`{служба}_sql_schema_init_seconds`, `_sql_migrations_applied`, `_sql_probe_failures`,
`_sql_pool_connections{state="total|idle|in_use"}`. Возможность `testing` даёт `SqlTestDb` —
временную базу на тестовом сервере; интеграционные проверки идут на живом PostgreSQL 18.
