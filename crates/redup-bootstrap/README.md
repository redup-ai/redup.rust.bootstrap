# redup-bootstrap

Ядро платформы: инстанс службы, модули, жизненный цикл и здоровье. Инстанс собирает модули, поднимает
слушатели и владеет жизненным циклом: запуск в порядке сборки, остановка по сигналу с дренажом под
таймаутом, readiness и liveness на `/readyz` и `/livez`. Модуль сообщает состояние дескриптором здоровья.

## Когда применять

- Служба запускается процессом и должна останавливаться без потери текущей работы.
- Модулю нужно следить за соседями и сообщать пробам о своей готовности.

## Пример

```rust
use redup_bootstrap::{Builder, Context, Module, ModuleError, NoSettings, Phase, async_trait};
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
let mut builder = Builder::new(&source)?; // source — redup_config::Source
builder.add::<Worker>(()).await?;
builder.build().run().await; // работает до сигнала и останавливается сама
```

Связи передаются значениями: модуль объявляет их типом `Args`, а сборка — аргументом. Правила описаны
в документации API: `cargo doc --open -p redup-bootstrap`. Устройство платформы — в [репозитории](https://github.com/redup-ai/redup.rust.bootstrap).

## Лицензия

MIT.
