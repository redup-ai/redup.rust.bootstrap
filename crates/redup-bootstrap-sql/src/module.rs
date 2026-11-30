//! Модуль PostgreSQL: пул соединений, зависимость `postgres:{database}` и накат схемы.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use redup_bootstrap::{
    Context, Dependency, DependencyRole, Health, Init, Module, ModuleError, Phase, WatchMode,
    async_trait,
};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use crate::config::SqlConfig;
use crate::error::SqlError;
use crate::init::SqlInit;
use crate::metrics::SqlMetrics;
use crate::probe::SqlProbe;
use crate::setup::SqlSetup;

/// PostgreSQL как зависимость службы.
///
/// Модуль владеет пулом соединений и зависимостью `postgres:{database}`. Прикладной модуль
/// получает ссылку на него аргументом сборки и отслеживает зависимость как критическую:
///
/// ```
/// # use redup_bootstrap_sql::SqlModule;
/// # async fn assemble(link: redup_bootstrap::Link<SqlModule>) {
/// if let Some(sql) = link.get() {
///     let _dependency = sql.dependency();
///     let _pool = sql.pool();
/// }
/// # }
/// ```
///
/// Накат схемы выполняется инициализацией зависимости по политике `sql.init`; та же функция
/// [`crate::SqlSchema::apply`] служит командой ручного наката утилиты службы.
pub struct SqlModule {
    config: Arc<SqlConfig>,
    pool: PgPool,
    dependency: Dependency,
    health: Health,
    migrations: usize,
}

#[async_trait]
impl Module for SqlModule {
    const NAME: &'static str = "Sql";
    type Config = SqlConfig;
    type Args = SqlSetup;

    async fn create(
        config: SqlConfig,
        setup: SqlSetup,
        ctx: &mut Context<'_>,
    ) -> Result<Self, ModuleError> {
        let application = ctx.service().name().to_owned();
        let pool = PgPoolOptions::new()
            .max_connections(config.max_pool_size())
            .acquire_timeout(config.connect_timeout())
            .connect_lazy_with(config.connection_options(
                config.database(),
                config.command_timeout(),
                &application,
            ));

        let metrics = SqlMetrics::new(ctx.meter()).map_err(metrics_error)?;
        SqlMetrics::register_pool(ctx.meter(), &pool).map_err(metrics_error)?;
        let metrics = Arc::new(metrics);

        let token = ctx.token();
        let migrations = setup.migration_count();
        let config = Arc::new(config);
        let setup = Arc::new(setup);
        let init_done = Arc::new(AtomicBool::new(false));

        warn_about_modes(&config);

        let name = format!("postgres:{}", config.database());
        let probe = SqlProbe::new(
            Arc::clone(&config),
            Arc::clone(&init_done),
            metrics.probe_failures.clone(),
        );
        let mut builder = ctx.dependency(&name).probe(probe);
        if let Some(mode) = config.watch() {
            builder = builder.mode(mode);
        }

        let run = {
            let config = Arc::clone(&config);
            let setup = Arc::clone(&setup);
            let init_done = Arc::clone(&init_done);
            let metrics = Arc::clone(&metrics);
            move || {
                let config = Arc::clone(&config);
                let setup = Arc::clone(&setup);
                let init_done = Arc::clone(&init_done);
                let metrics = Arc::clone(&metrics);
                let token = token.clone();
                async move {
                    let started = Instant::now();
                    let applied = crate::schema::apply_owned(Arc::clone(&config), setup, token)
                        .await
                        .map_err(|error| -> ModuleError { Box::new(error) })?;
                    init_done.store(true, Ordering::Release);
                    let elapsed = started.elapsed();
                    metrics.schema_init.observe(elapsed.as_secs_f64());
                    metrics.migrations_applied.increment(applied.migrations());
                    tracing::info!(
                        database = config.database(),
                        migrations = applied.migrations(),
                        elapsed_ms = elapsed.as_millis(),
                        "schema is initialized"
                    );
                    Ok(())
                }
            }
        };
        let init = match config.init() {
            SqlInit::None => None,
            SqlInit::Once => Some(Init::once(run)),
            SqlInit::OnEachReconnect => Some(Init::each_reconnect(run)),
        };
        if let Some(init) = init {
            builder = builder.init(init);
        }
        let dependency = builder
            .start()
            .map_err(|error| -> ModuleError { Box::new(error) })?;

        let health = ctx.health();
        health.track(&dependency, DependencyRole::Critical);
        health.set(Phase::Serving);

        tracing::info!(
            connection = config.describe(),
            init = config.init().as_str(),
            watch = ?config.watch(),
            max_pool_size = config.max_pool_size(),
            migrations,
            "PostgreSQL dependency is configured"
        );

        Ok(Self {
            config,
            pool,
            dependency,
            health,
            migrations,
        })
    }

    async fn drain(&self) -> Result<(), ModuleError> {
        self.health.set(Phase::NotServing);
        Ok(())
    }

    async fn stop(&self) -> Result<(), ModuleError> {
        self.health.set(Phase::NotServing);
        self.pool.close().await;
        Ok(())
    }

    fn details(&self) -> Vec<(String, String)> {
        vec![
            ("connection".to_owned(), self.config.describe()),
            ("init".to_owned(), self.config.init().as_str().to_owned()),
            (
                "watch".to_owned(),
                self.config
                    .watch()
                    .map_or_else(|| "inherited".to_owned(), watch_name),
            ),
            (
                "pool".to_owned(),
                format!("{} total, {} idle", self.pool.size(), self.pool.num_idle()),
            ),
            ("migrations".to_owned(), self.migrations.to_string()),
        ]
    }
}

impl SqlModule {
    /// Пул соединений с базой службы.
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Имя базы службы.
    pub fn database(&self) -> &str {
        self.config.database()
    }

    /// Схема службы; `None` — `public`.
    pub fn schema(&self) -> Option<&str> {
        self.config.schema()
    }

    /// Зависимость `postgres:{database}`: её отслеживает здоровье прикладного модуля.
    pub fn dependency(&self) -> &Dependency {
        &self.dependency
    }

    /// Настройки подключения.
    pub fn config(&self) -> &SqlConfig {
        &self.config
    }
}

/// Предупреждения о сочетаниях, в которых накат заведомо не повторится.
fn warn_about_modes(config: &SqlConfig) {
    let Some(watch) = config.watch() else {
        return;
    };
    if config.init() == SqlInit::OnEachReconnect
        && matches!(watch, WatchMode::Placebo | WatchMode::Startup)
    {
        tracing::warn!(
            watch = ?watch,
            "sql.init is onEachReconnect but the watch mode is placebo or startup: re-initialization will never trigger"
        );
    }
    if config.init() == SqlInit::None && watch == WatchMode::Placebo {
        tracing::warn!(
            "sql.init is none and the watch mode is placebo: the dependency neither probes nor initializes"
        );
    }
}

/// Запись режима наблюдения для сведений о модуле.
fn watch_name(mode: WatchMode) -> String {
    match mode {
        WatchMode::Full => "full",
        WatchMode::Once => "once",
        WatchMode::Placebo => "placebo",
        WatchMode::Startup => "startup",
        WatchMode::StartupThenObserve => "startupThenObserve",
    }
    .to_owned()
}

/// Ошибка создания инструментов метрик.
fn metrics_error(error: redup_bootstrap::MetricError) -> ModuleError {
    Box::new(SqlError::Metrics(error))
}

#[cfg(test)]
mod tests {
    use super::watch_name;
    use redup_bootstrap::WatchMode;

    #[test]
    fn watch_names_follow_the_configuration_spelling() {
        assert_eq!(watch_name(WatchMode::Full), "full");
        assert_eq!(watch_name(WatchMode::Once), "once");
        assert_eq!(watch_name(WatchMode::Placebo), "placebo");
        assert_eq!(watch_name(WatchMode::Startup), "startup");
        assert_eq!(
            watch_name(WatchMode::StartupThenObserve),
            "startupThenObserve"
        );
    }
}
