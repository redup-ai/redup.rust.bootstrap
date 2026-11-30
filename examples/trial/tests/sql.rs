//! Сквозной сценарий PostgreSQL: накат схемы, пул и отчёт о базе через gRPC.

#![cfg(unix)]
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

mod common;

use common::{Result, Trial, free_port, get, wait_ready};
use redup_bootstrap_sql::testing::SqlTestDb;
use tonic::transport::Channel;
use trial::contract::generated::DbInfoRequest;
use trial::contract::generated::trial_client::TrialClient;

/// Административная база тестового сервера по умолчанию.
const DEFAULT_ADMIN_URL: &str = "postgres://postgres:password@127.0.0.1:5432/postgres";

/// Адрес и учётные данные тестового сервера.
struct Server {
    host: String,
    port: u16,
    username: String,
    password: String,
    admin_url: String,
}

impl Server {
    /// Сервер из `REDUP_SQL_TEST_URL` или локальный по умолчанию.
    fn from_environment() -> Self {
        let admin_url =
            std::env::var("REDUP_SQL_TEST_URL").unwrap_or_else(|_| DEFAULT_ADMIN_URL.to_owned());
        let rest = admin_url
            .strip_prefix("postgres://")
            .expect("a postgres:// URL");
        let (authority, rest) = rest.split_once('@').expect("credentials");
        let (username, password) = authority.split_once(':').expect("a password");
        let rest = rest.split('?').next().unwrap_or(rest);
        let (host_port, _) = rest.split_once('/').expect("a database");
        let (host, port) = host_port.split_once(':').expect("a port");
        Self {
            host: host.to_owned(),
            port: port.parse().expect("the port"),
            username: username.to_owned(),
            password: password.to_owned(),
            admin_url,
        }
    }
}

#[tokio::test]
async fn the_service_applies_migrations_and_queries_the_pool() -> Result<()> {
    let server = Server::from_environment();
    let database = SqlTestDb::create(&server.admin_url, "trial_sql").await?;
    let name = database.name().to_owned();

    let rest = free_port();
    let grpc = free_port();
    let config = format!(
        "bootstrap:\n\
         \x20 rest:\n\
         \x20   host: 127.0.0.1\n\
         \x20   port: {rest}\n\
         \x20 grpc:\n\
         \x20   host: 127.0.0.1\n\
         \x20   port: {grpc}\n\
         \x20   transcoding: ~\n\
         sql:\n\
         \x20 host: {host}\n\
         \x20 port: {port}\n\
         \x20 database: {name}\n\
         \x20 username: {username}\n\
         \x20 password: {password}\n\
         \x20 ensureDatabase: false\n\
         \x20 init: once\n",
        host = server.host,
        port = server.port,
        username = server.username,
        password = server.password,
    );
    let trial = Trial::start(&config, rest).await?;
    assert!(wait_ready(rest).await, "the service is not ready");

    let channel = Channel::from_shared(format!("http://127.0.0.1:{grpc}"))?
        .connect()
        .await?;
    let mut client = TrialClient::new(channel);
    let info = client.db_info(DbInfoRequest {}).await?.into_inner();
    assert_eq!(info.database, name);
    assert_eq!(info.schema, "public");
    assert_eq!(info.notes, 0);
    assert_eq!(info.migrations, 1);

    let metrics = get(rest, "/metrics").await?;
    for name in [
        "trial_sql_pool_connections",
        "trial_sql_schema_init_seconds",
        "trial_sql_migrations_applied_total",
    ] {
        assert!(metrics.body.contains(name), "{name}: {}", metrics.body);
    }

    drop(trial);
    database.drop_database().await?;
    Ok(())
}
