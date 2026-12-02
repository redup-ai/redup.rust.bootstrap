# redup-bootstrap-rest

Транскодинг gRPC в REST платформы `redup.rust.bootstrap`: HTTP-маршруты из `google.api.http`,
JSON по правилам proto, плоское тело ошибки и документ OpenAPI 3.1.

Крейт — транспорт: инстанс поднимает маршруты сам, когда у привязанных служб есть аннотации, а
ядро передаёт ему тот же gRPC-роутер. Транскодированный вызов идёт в процессе: предел, метрики,
корреляция, сроки и контракт ошибок gRPC действуют, сетевой петли нет.

## Правила

* Маршруты и документ OpenAPI готовит `redup-stubgen`: `GrpcService::ROUTES` и
  `GrpcService::OPENAPI`.
* `get`, `post`, `put`, `patch`, `delete` и составной глагол (`{id}:describe`), параметры пути,
  `body: "*"` и пустое тело, query-параметры, `additional_bindings`.
* JSON: значения по умолчанию, int64 строкой, поля camelCase, enum строкой; `removeEnumPrefix`
  (по умолчанию true) срезает префикс имени типа. Вход принимает и полное, и срезанное имя enum;
  неизвестные поля игнорируются.
* Ошибки: на транскодинге `safe` по умолчанию — `{code,status,message,reason}`; в `full` —
  `google.rpc.Status` с details. HTTP-статус — стандартная таблица, `ResourceExhausted` → 429.
* OpenAPI 3.1 — на пакет proto, отдаётся по `/openapi/{контракт}.json`.
* Тело REST-запроса — до 200 МиБ: JSON-проекция блоба в base64 примерно на треть больше
  исходных данных; тела крупнее передаются через gRPC.

## Настройки

Секция `grpc.transcoding`: `port` (8081), `enableOpenApi` (true), `removeEnumPrefix` (true),
`errorExposure` (safe). Порт может совпадать с `rest.port`; конфликт маршрутов с нативными путями —
ошибка старта. HTTP-сжатие и предел задаются в секции `rest`.
