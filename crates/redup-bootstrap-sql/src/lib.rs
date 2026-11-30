//! PostgreSQL как зависимость службы: пул соединений, схема и миграции.
//!
//! Модуль [`SqlModule`] включается секцией `sql` и владеет пулом `sqlx` и зависимостью
//! `postgres:{database}`. Прикладной модуль получает ссылку на него аргументом сборки и
//! отслеживает зависимость как критическую — отдельный зонд ему не нужен.
//!
//! Схема ведётся нумерованными миграциями. Накат выполняет [`SqlSchema::apply`]: создаёт базу при
//! необходимости, берёт advisory-лок, применяет недостающие миграции и записывает их в таблицу
//! `_sqlx_migrations`. Та же функция служит командой ручного наката утилиты службы, поэтому
//! старт и `db init` накатывают ровно одно и то же.
//!
//! ```ignore
//! use redup_bootstrap_sql::{SqlModule, SqlSetup};
//!
//! static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");
//!
//! builder
//!     .add::<SqlModule>(SqlSetup::new().migrations(&MIGRATOR))
//!     .await?;
//! ```
//!
//! Служба, которая умеет жить без базы, добавляет модуль через
//! [`Builder::optional`](redup_bootstrap::Builder::optional): без секции `sql` ссылка остаётся
//! пустой. Политика `sql.init` задаёт, когда накатывать схему (`none`, `once`,
//! `onEachReconnect`); `sql.watch` переопределяет режим наблюдения зависимости.
//!
//! Метрики пакета: `{служба}_sql_schema_init_seconds`, `{служба}_sql_probe_failures`,
//! `{служба}_sql_migrations_applied` и `{служба}_sql_pool_connections{state}`.
//!
//! Возможность `testing` даёт `testing::SqlTestDb` — отдельную базу на тестовом сервере.

mod config;
mod error;
mod identifier;
mod init;
mod metrics;
mod module;
mod probe;
mod schema;
mod setup;
mod sqlstate;
mod ssl_mode;
#[cfg(feature = "testing")]
pub mod testing;

pub use config::SqlConfig;
pub use error::SqlError;
pub use init::SqlInit;
pub use module::SqlModule;
pub use schema::{Applied, SqlSchema};
pub use setup::{DEFAULT_LOCK_KEY, SqlSetup};
pub use ssl_mode::SqlSslMode;
