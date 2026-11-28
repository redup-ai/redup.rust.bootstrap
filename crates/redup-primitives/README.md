# redup-primitives

Типы-значения платформы redup: адрес службы, размер, длительность, момент времени, отпечаток
в 128 бит и запись чисел для человека.

Одно и то же значение читается из текста и пишется в текст одним кодом — в конфигурации,
в командной строке, в журнале и в сообщениях утилиты. Что записано, то и читается.

## Когда применять

- Значение приходит текстом и должно быть проверено при чтении, а не при первом использовании.
- Число или длительность нужно напечатать коротко: `10.2KB`, `5h`, `2.05kdoc/s`.

Это нижний слой платформы: остальные её крейты опираются на него. Прямая зависимость одна — `time`.

## Пример

```rust
use redup_primitives::{Address, Hash128, HumanCount, HumanDuration, Timestamp, parse_duration, parse_size};

let size: u32 = parse_size("128Mi")?; // 134217728
let timeout = parse_duration("15s")?; // std::time::Duration
let address = Address::parse("https://api.example.com")?;
let moment: Timestamp = "2026-11-28 17:35:04Z".parse()?;
let fingerprint: Hash128 = "3f2504e04f8941d39a0c0305e82c3301".parse()?;

assert_eq!(size.to_human_bi(), "128MiB");
assert_eq!(timeout.to_delta_time(), "15s");
assert_eq!(address.port(), 443);
assert_eq!(moment.to_string(), "2026-11-28 17:35:04Z");
```

Правила чтения каждого значения описаны в документации API: `cargo doc --open -p redup-primitives`.
Устройство платформы и её принципы — в [репозитории](https://github.com/redup-ai/redup.rust.bootstrap).

## Лицензия

MIT.
