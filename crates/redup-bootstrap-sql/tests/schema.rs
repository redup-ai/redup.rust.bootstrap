//! Интеграционные проверки наката на живом PostgreSQL 18.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

mod support;

use std::time::Duration;

use redup_bootstrap_sql::{SqlError, SqlSchema};
use sqlx::postgres::PgPoolOptions;
use tokio_util::sync::CancellationToken;

use support::{Server, connect, database_name, migrations, scalar};

/// Пустой токен отмены.
fn token() -> CancellationToken {
    CancellationToken::new()
}

#[tokio::test]
async fn creates_the_database_and_applies_migrations_once() {
    let server = Server::from_environment();
    let name = database_name("sqlensure");
    let config = server.config(&name, "  ensureDatabase: true\n  init: once\n");
    let setup = migrations(&[
        (
            1,
            "CREATE TABLE items (id BIGINT PRIMARY KEY, name TEXT NOT NULL);",
        ),
        (2, "INSERT INTO items (id, name) VALUES (1, 'one');"),
    ]);

    let first = SqlSchema::apply(&config, &setup, &token())
        .await
        .expect("the schema is applied");
    assert_eq!(first.migrations(), 2);

    let mut connection = connect(&server, &name).await;
    let items: i64 = scalar(&mut connection, "SELECT count(*) FROM items").await;
    assert_eq!(items, 1);
    let recorded: i64 = scalar(&mut connection, "SELECT count(*) FROM _sqlx_migrations").await;
    assert_eq!(recorded, 2);

    let second = SqlSchema::apply(&config, &setup, &token())
        .await
        .expect("the schema is applied again");
    assert_eq!(second.migrations(), 0);
    let recorded: i64 = scalar(&mut connection, "SELECT count(*) FROM _sqlx_migrations").await;
    assert_eq!(recorded, 2);

    drop(connection);
    server.drop_database(&name).await;
}

#[tokio::test]
async fn the_schema_is_created_and_used_by_the_pool() {
    let server = Server::from_environment();
    let name = database_name("sqlschema");
    let config = server.config(&name, "  schema: \"svc app\"\n");
    let setup = migrations(&[(1, "CREATE TABLE items (id BIGINT PRIMARY KEY);")]);

    let applied = SqlSchema::apply(&config, &setup, &token())
        .await
        .expect("the schema is applied");
    assert_eq!(applied.migrations(), 1);

    let mut connection = connect(&server, &name).await;
    let table: bool = scalar(
        &mut connection,
        "SELECT EXISTS (SELECT 1 FROM information_schema.tables \
         WHERE table_schema = 'svc app' AND table_name = 'items')",
    )
    .await;
    assert!(table);
    let records: bool = scalar(
        &mut connection,
        "SELECT EXISTS (SELECT 1 FROM information_schema.tables \
         WHERE table_schema = 'svc app' AND table_name = '_sqlx_migrations')",
    )
    .await;
    assert!(records);
    drop(connection);

    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(config.connect_options(&name, Duration::from_secs(5)))
        .await
        .expect("a pool");
    let current: Option<String> = sqlx::query_scalar("SELECT current_schema()")
        .fetch_one(&pool)
        .await
        .expect("the current schema");
    assert_eq!(current.as_deref(), Some("svc app"));
    pool.close().await;

    server.drop_database(&name).await;
}

#[tokio::test]
async fn concurrent_replicas_apply_a_migration_once() {
    let server = Server::from_environment();
    let name = database_name("sqlconcurrent");
    let config = server.config(&name, "");
    let setup = migrations(&[(
        1,
        "SELECT pg_sleep(0.3); CREATE TABLE items (id BIGINT PRIMARY KEY);",
    )]);

    let (first, second) = tokio::join!(
        SqlSchema::apply(&config, &setup, &token()),
        SqlSchema::apply(&config, &setup, &token()),
    );
    let first = first.expect("the first replica");
    let second = second.expect("the second replica");
    assert_eq!(first.migrations() + second.migrations(), 1);

    let mut connection = connect(&server, &name).await;
    let recorded: i64 = scalar(&mut connection, "SELECT count(*) FROM _sqlx_migrations").await;
    assert_eq!(recorded, 1);
    let items: Option<String> = scalar(&mut connection, "SELECT to_regclass('items')::text").await;
    assert_eq!(items.as_deref(), Some("items"));

    drop(connection);
    server.drop_database(&name).await;
}

#[tokio::test]
async fn a_slow_migration_stops_at_the_script_timeout_and_retries() {
    let server = Server::from_environment();
    let name = database_name("sqltimeout");
    let setup = migrations(&[(
        1,
        "SELECT pg_sleep(2); CREATE TABLE slow (id BIGINT PRIMARY KEY);",
    )]);

    let short = server.config(
        &name,
        "  scriptTimeout: 200ms\n  initTimeout: 10s\n  ensureDatabase: true\n",
    );
    let error = SqlSchema::apply(&short, &setup, &token())
        .await
        .expect_err("the migration is too slow");
    assert!(matches!(error, SqlError::Migration(_)), "{error}");

    let long = server.config(&name, "");
    let applied = SqlSchema::apply(&long, &setup, &token())
        .await
        .expect("the migration is retried with the longer limit");
    assert_eq!(applied.migrations(), 1);

    let mut connection = connect(&server, &name).await;
    let table: Option<String> = scalar(&mut connection, "SELECT to_regclass('slow')::text").await;
    assert_eq!(table.as_deref(), Some("slow"));

    drop(connection);
    server.drop_database(&name).await;
}

#[tokio::test]
async fn changed_or_missing_migrations_are_rejected() {
    let server = Server::from_environment();
    let name = database_name("sqlhistory");
    let config = server.config(&name, "");
    let initial = migrations(&[
        (1, "CREATE TABLE first (id BIGINT PRIMARY KEY);"),
        (2, "CREATE TABLE second (id BIGINT PRIMARY KEY);"),
    ]);
    SqlSchema::apply(&config, &initial, &token())
        .await
        .expect("the initial schema");

    let changed = migrations(&[(1, "CREATE TABLE other (id BIGINT PRIMARY KEY);")]);
    let error = SqlSchema::apply(&config, &changed, &token())
        .await
        .expect_err("the applied migration changed");
    assert!(matches!(error, SqlError::Migration(_)), "{error}");

    let incomplete = migrations(&[(1, "CREATE TABLE first (id BIGINT PRIMARY KEY);")]);
    let error = SqlSchema::apply(&config, &incomplete, &token())
        .await
        .expect_err("the applied migration is missing from the set");
    assert!(matches!(error, SqlError::Migration(_)), "{error}");

    server.drop_database(&name).await;
}
