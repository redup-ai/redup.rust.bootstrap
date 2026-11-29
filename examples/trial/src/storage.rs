//! Хранилище: поставщик для обработчика.

use redup_abstractions::{Health, Phase};
use redup_bootstrap::{Context, Module, ModuleError, NoSettings, async_trait};

/// Хранилище. Здесь оно только сообщает, что готово; обработчик получает его по связи.
pub(crate) struct Storage {
    health: Health,
}

#[async_trait]
impl Module for Storage {
    const NAME: &'static str = "Storage";
    type Config = NoSettings;
    type Args = ();

    async fn create(_: NoSettings, (): (), ctx: &mut Context<'_>) -> Result<Self, ModuleError> {
        let health = ctx.health();
        health.set(Phase::Serving);
        Ok(Self { health })
    }

    async fn start(&self) -> Result<(), ModuleError> {
        println!("event: storage start");
        Ok(())
    }

    async fn drain(&self) -> Result<(), ModuleError> {
        println!("event: storage drain");
        Ok(())
    }

    async fn stop(&self) -> Result<(), ModuleError> {
        println!("event: storage stop");
        Ok(())
    }

    fn details(&self) -> Vec<(String, String)> {
        vec![(
            "phase".to_owned(),
            self.health.snapshot().phase().to_string(),
        )]
    }
}
