# redup-bootstrap

Ядро платформы: инстанс службы, модули, жизненный цикл, здоровье, журнал, метрики, нагрузка
и страницы сведений. Инстанс собирает модули, поднимает слушатели и владеет жизненным циклом:
запуск в порядке сборки, остановка по сигналу с дренажом, readiness и liveness на `/readyz` и `/livez`.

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
включается возможностью `otlp`. HTTP-поверхности принимают тела запросов до 1 ГиБ — умолчания извлекателей axum в 2 МиБ мало для документов. Правила — `cargo doc --open -p redup-bootstrap`.

Секция `bootstrap.memory`: `mmapThreshold` (2 МиБ по умолчанию) фиксирует порог mmap glibc — крупные буферы возвращаются системе сразу после освобождения; `~` или ноль оставляют настройку glibc как есть. `MemoryDiagnostics` с `collect=true` освобождает неиспользуемую память.
Аллокатор выбирается при сборке службы: по умолчанию glibc; возможность `allocator-mimalloc` и крейт `mimalloc` с `#[global_allocator]` включают mimalloc, и тогда `mmapThreshold` не действует, а `collect` вызывает `mi_collect`.

Зонд зависимости по стандартному контракту состояния — `grpc_probe`: тот же адрес, что у службы, полное имя её gRPC-контракта.

## Лицензия

MIT.
