//! Эталонная служба: жизненный цикл, пробы и остановку по сигналу проверяют настоящим процессом.
//!
//! Сборка показывает, как связи передаются значениями: обработчик получает хранилище ссылкой.
//! Каталог с конфигурацией задаёт переменная `TRIAL_CONFIG`.

mod storage;
mod worker;

use std::process::ExitCode;

use redup_bootstrap::{Builder, Error};
use redup_config::Source;
use tracing_subscriber::EnvFilter;

use crate::storage::Storage;
use crate::worker::Worker;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_target(false)
        .init();
    let directory = std::env::var("TRIAL_CONFIG").unwrap_or_else(|_| ".".to_owned());
    let source = Source::directory(directory);
    match assemble(&source).await {
        Ok(instance) => instance.run().await,
        Err(error) => {
            eprintln!("trial: {error}");
            ExitCode::from(1)
        }
    }
}

async fn assemble(source: &Source) -> Result<redup_bootstrap::Instance, Error> {
    let mut builder = Builder::new(source)?;
    let storage = builder.add::<Storage>(()).await?;
    builder.add::<Worker>(storage).await?;
    Ok(builder.build())
}
