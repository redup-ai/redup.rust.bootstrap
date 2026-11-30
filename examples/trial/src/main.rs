//! Эталонная служба: жизненный цикл, пробы, метрики и остановку по сигналу проверяют настоящим
//! процессом.
//!
//! Сборка показывает, как связи передаются значениями: обработчик получает хранилище ссылкой.
//! Каталог с конфигурацией задаёт переменная `TRIAL_CONFIG`.

use std::process::ExitCode;

use redup_bootstrap::{Builder, Error, Service};
use redup_bootstrap_auth::AuthModule;
use redup_bootstrap_mcp::{McpCatalog, McpModule};
use redup_bootstrap_sql::{SqlModule, SqlSetup};
use redup_config::Source;

use trial::api::{Api, ApiArgs};
use trial::storage::Storage;
use trial::worker::Worker;

#[tokio::main]
async fn main() -> ExitCode {
    let directory = std::env::var("TRIAL_CONFIG").unwrap_or_else(|_| ".".to_owned());
    let source = Source::directory(directory);
    let service = Service::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
    match assemble(&source, &service).await {
        Ok(instance) => instance.run().await,
        Err(error) => {
            eprintln!("trial: {error}");
            ExitCode::from(1)
        }
    }
}

/// Миграции эталонной службы: встроены в двоичный файл при сборке.
static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

async fn assemble(source: &Source, service: &Service) -> Result<redup_bootstrap::Instance, Error> {
    let mut builder = Builder::new(source, service.clone())?;
    let mcp = McpCatalog::new();
    let sql = builder
        .optional::<SqlModule>(SqlSetup::new().migrations(&MIGRATOR))
        .await?;
    let storage = builder.add::<Storage>(()).await?;
    builder.add::<Worker>(storage).await?;
    builder
        .add::<Api>(ApiArgs {
            mcp: mcp.clone(),
            sql,
        })
        .await?;
    // Поставщик защиты поверхности MCP — модуль Auth — обязан идти раньше шлюза.
    builder.optional::<AuthModule>(()).await?;
    builder.optional::<McpModule>(mcp).await?;
    Ok(builder.build())
}
