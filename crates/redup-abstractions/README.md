# redup-abstractions

Контракты состояния службы: здоровье модуля, зависимость от соседа и зонд.

Модуль сообщает состояние дескриптором `Health`: задаёт фазу, заявляет и снимает проблемы, полагается
на зависимости. Инстанс собирает состояния модулей и проецирует их на пробы.

## Когда применять

- Модуль сообщает о своём состоянии и полагается на соседей.
- Нужен свой зонд зависимости — тип реализует `Probe`.

Крейт не знает ни об инстансе, ни о конфигурации: зонды запускает и состояние читает `redup-bootstrap`.

## Пример

```rust
use redup_abstractions::{DependencyRole, Health, Phase};

let health = Health::new();
health.set(Phase::Serving);
health.problem("cache", "cache is unavailable");
assert!(health.snapshot().is_degraded()); // Serving с проблемой — деградация

health.clear_problem("cache");
health.track(&dependency, DependencyRole::Critical);
// Пока критическая зависимость не готова — Starting, когда недоступна — NotServing.
```

Правила агрегации описаны в документации API: `cargo doc --open -p redup-abstractions`.
Устройство платформы — в [репозитории](https://github.com/redup-ai/redup.rust.bootstrap).

## Лицензия

MIT.
