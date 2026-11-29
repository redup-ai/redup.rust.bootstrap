//! Обработчик: зависит от хранилища и от соседа, за которым следит зонд; считает метрики и
//! отчитывается о фоновой работе в нагрузке.

use std::path::Path;
use std::time::Duration;

use redup_abstractions::{DependencyRole, Phase};
use redup_bootstrap::{
    Context, Counter, CustomProbe, Link, Load, LoadKind, Module, ModuleError, Unit, async_trait,
};
use redup_config::Config;
use tokio_util::sync::CancellationToken;

use crate::storage::Storage;

/// Настройки обработчика.
#[derive(Debug, Clone, Default, PartialEq, Config)]
pub(crate) struct WorkerSettings {
    /// Сколько длится дренаж.
    drain: Duration,
    /// Файл-признак: сосед доступен, пока файл существует. Пусто — сосед недоступен.
    neighbour: String,
    /// Период фоновой работы. Нуль — фоновой работы нет.
    tick: Duration,
}

/// Обработчик: фоновая работа, здоровье, метрики и зависимость от соседа.
pub(crate) struct Worker {
    settings: WorkerSettings,
    load: Load,
    token: CancellationToken,
    processed: Counter,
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
        let processed =
            ctx.meter()
                .counter("job_processed", Unit::Count, "Обработанные задачи.")?;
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
        Ok(Self {
            settings,
            load: ctx.load(),
            token: ctx.token(),
            processed,
        })
    }

    async fn start(&self) -> Result<(), ModuleError> {
        println!("event: worker start");
        if self.settings.tick.is_zero() {
            return Ok(());
        }
        let load = self.load.clone();
        let token = self.token.clone();
        let processed = self.processed.clone();
        let tick = self.settings.tick;
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = token.cancelled() => return,
                    _ = tokio::time::sleep(tick) => {}
                }
                // Время фоновой работы попадает в `worker_load`.
                let _work = load.work(LoadKind::Worker);
                tokio::time::sleep(tick / 2).await;
                processed.increment(1);
            }
        });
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
        vec![
            ("drain".to_owned(), format!("{:?}", self.settings.drain)),
            ("tick".to_owned(), format!("{:?}", self.settings.tick)),
        ]
    }
}
