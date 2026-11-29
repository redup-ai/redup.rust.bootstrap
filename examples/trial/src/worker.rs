//! Обработчик: зависит от хранилища и от соседа, за которым следит зонд.

use std::path::Path;
use std::time::Duration;

use redup_abstractions::{DependencyRole, Phase};
use redup_bootstrap::{Context, CustomProbe, Link, Module, ModuleError, async_trait};
use redup_config::Config;

use crate::storage::Storage;

/// Настройки обработчика.
#[derive(Debug, Clone, Default, PartialEq, Config)]
pub(crate) struct WorkerSettings {
    /// Сколько длится дренаж.
    drain: Duration,
    /// Файл-признак: сосед доступен, пока файл существует. Пусто — сосед недоступен.
    neighbour: String,
}

/// Обработчик: фоновая работа, здоровье и зависимость от соседа.
pub(crate) struct Worker {
    settings: WorkerSettings,
}

#[async_trait]
impl Module for Worker {
    const NAME: &'static str = "Worker";
    type Config = WorkerSettings;
    type Args = Link<Storage>;

    async fn create(
        settings: WorkerSettings,
        storage: Link<Storage>,
        ctx: &mut Context<'_>,
    ) -> Result<Self, ModuleError> {
        storage.required()?;
        let health = ctx.health();
        let flag = settings.neighbour.clone();
        let neighbour = ctx
            .dependency("neighbour")
            .probe(CustomProbe::new(move |attempt| {
                let flag = flag.clone();
                async move {
                    tokio::select! {
                        _ = attempt.token().cancelled() => Err("the attempt is cancelled".into()),
                        available = tokio::task::spawn_blocking(move || Path::new(&flag).exists()) => {
                            Ok(available.unwrap_or(false))
                        }
                    }
                }
            }))
            .start()?;
        health.track(&neighbour, DependencyRole::Critical);
        health.set(Phase::Serving);
        Ok(Self { settings })
    }

    async fn start(&self) -> Result<(), ModuleError> {
        println!("event: worker start");
        Ok(())
    }

    async fn drain(&self) -> Result<(), ModuleError> {
        println!("event: worker drain");
        tokio::time::sleep(self.settings.drain).await;
        println!("event: worker drained");
        Ok(())
    }

    async fn stop(&self) -> Result<(), ModuleError> {
        println!("event: worker stop");
        Ok(())
    }

    fn details(&self) -> Vec<(String, String)> {
        vec![("drain".to_owned(), format!("{:?}", self.settings.drain))]
    }
}
