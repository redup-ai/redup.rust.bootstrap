# redup-cliar

Каркас утилит командной строки платформы `redup.rust.bootstrap`: команды на `clap`, журнал
с колонками и сменой уровня на лету, статус-футер, горячие клавиши, сигналы и коды выхода.

Утилита описывает команду структурой `clap`; та же структура служит схемой инструмента MCP.
Выполнение получает контекст с отменой, выводом, журналом и терминалом.

```rust
use redup_cliar::{App, Command, Context, Result};

#[derive(Debug, clap::Args, schemars::JsonSchema)]
struct Greet {
    /// Name to greet.
    #[arg(long, default_value = "world")]
    name: String,
}

impl Command for Greet {
    async fn run(self, context: Context) -> Result<()> {
        context.line(format!("hello, {}", self.name))
    }
}

let mut app = App::new("hello", "Пример утилиты", "1.0.0");
app.command::<Greet>("greet", "Say hello");
```

## Журнал

Колонки включаются глобальными опциями `-p` (время процесса), `-t` (время суток), `-l` (уровень)
и `-g` (источник). Краткие `-T`, `-D`, `-I`, `-W`, `-E`, `-F` задают границу уровня; `--log-level`
делает то же по имени. Побеждает последнее указание. В неинтерактивном режиме цвет отключается,
футер не ставится.

Горячие клавиши Ctrl/Shift+↑ и Ctrl/Shift+↓ меняют уровень на лету. Слушатель выключается
ручкой `App::disable_log_level_hotkeys` для утилит, читающих стандартный ввод.
