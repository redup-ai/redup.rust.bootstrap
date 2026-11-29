# redup-bootstrap

Ядро платформы: инстанс службы, модули, жизненный цикл, здоровье, журнал, метрики, нагрузка
и страницы сведений. Инстанс собирает модули, поднимает слушатели и владеет жизненным циклом:
запуск в порядке сборки, остановка по сигналу с дренажом, readiness и liveness на `/readyz` и `/livez`.

## Когда применять

- Служба запускается процессом и должна останавливаться без потери текущей работы.
- Модулю нужно следить за соседями и сообщать пробам о своей готовности.

## Пример

```rust
use redup_bootstrap::{Builder, Context, Module, ModuleError, NoSettings, Phase, Service, async_trait};
struct Worker;
#[async_trait]
impl Module for Worker {
    const NAME: &'static str = "Worker";
    type Config = NoSettings;
    type Args = ();
    async fn create(_: NoSettings, (): (), ctx: &mut Context<'_>) -> Result<Self, ModuleError> {
        ctx.health().set(Phase::Serving);
        Ok(Self)
    }
}
let service = Service::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
let mut builder = Builder::new(&source, service)?; // source — redup_config::Source
builder.add::<Worker>(()).await?;
builder.build().run().await; // работает до сигнала и останавливается сама
```

Связи передаются значениями: модуль объявляет их типом `Args`, а сборка — аргументом. Прикладные
метрики модуль получает в контексте (`ctx.meter()`), учёт нагрузки — `ctx.load()`. Журнал в двух
форматах, метрики на `/metrics`, страницы `/info` и `/config` работают из коробки; экспорт OTLP
включается возможностью `otlp`. Правила — `cargo doc --open -p redup-bootstrap`.

## Лицензия

MIT.
