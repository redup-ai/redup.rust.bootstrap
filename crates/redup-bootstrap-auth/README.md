# redup-bootstrap-auth

Аутентификация входящих запросов по JWT и OpenID Connect: служба — Resource Server,
проверка токена офлайновая (подпись, срок, издатель, аудитория), ключи издателя берутся
из discovery/JWKS и кэшируются.

```rust
let auth = builder.optional::<AuthModule>(()).await?; // без секции auth проверки выключены
builder.add::<AuthModule>(()).await?;                 // публичная служба: секция обязательна
```
Модуль Auth идёт раньше интеграций, которым нужна защита поверхности (например, `McpModule`).

## Конфигурация

Секция `auth`: `surfaces` (`grpc`, `transcoding`, `mcp`, `rest`; режимы `enforce`, `shadow`,
`off`, `optional`; умолчание `enforce`), `trustedIssuers` (обязателен; `*` только в последнем
сегменте пути), `audience` (`~` — без проверки с предупреждением), `validAlgorithms` (RS256),
`headerNames` (authorization), `clockSkew` (0s), `keysRefreshCooldown` (30s),
`anonymousMethods`, `optionalMethods`, `stepUpMethods`, `stepUpClaim` (step_up).

`enforce` закрывает вызов при отказе; `shadow` только пишет предупреждение и метрику; `optional`
без токена пропускает анонимно, а невалидный токен игнорирует; `off` не проверяет поверхность.
Анонимность и опциональность объявляются конфигом и proto-маркерами `[anonymous]`,
`[optional-auth]`; step-up — маркером `[step-up]` и claim-политикой `{"acr", "max_age"}`.
`grpc.health.v1.Health` анонимен всегда; инфраструктура REST анонимна, а нативные REST-поверхности
защищаются через `SurfaceGuard` поверхности `rest`. Step-up на MCP не действует: шлюз проверяет
запрос целиком.

## Принципал и ошибки

Проверенная идентичность кладётся в расширения запроса: `request.extensions().get::<Principal>()`;
обязательный принципал даёт `require(...)` с `AUTH_REQUIRED`. На опциональном методе с просроченным
подлинным токеном доступен `ExpiredPrincipal` — только для атрибуции. Отказы: `AUTH_HEADER_MISSING`, `JWT_INVALID`, `JWT_EXPIRED`, `ISSUER_UNTRUSTED`,
`AUDIENCE_MISMATCH`, `STEP_UP_REQUIRED`, `STEP_UP_POLICY_INVALID` (UNAUTHENTICATED),
`AUTH_KEYS_UNAVAILABLE` (UNAVAILABLE). На HTTP — плоское тело `{"code","status","message","reason"}`.

Метрики: `{служба}_auth_requests` (`outcome` = `ok`, `anonymous`, `optional`, `expired`,
`ignored`, `rejected`, `unavailable`, `step_up_required`) и `{служба}_auth_token_validation_seconds`.
Маршруты ключей (`keysRoutes`) и зонды издателя — следующий этап. Для тестов служб есть
возможность `testing`: локальный издатель с discovery, JWKS и подписью токенов.
