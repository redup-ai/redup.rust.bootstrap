//! Обязательное подключение Sql: без секции `sql` служба не стартует.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use redup_bootstrap::{Builder, Service};
use redup_bootstrap_sql::{SqlModule, SqlSetup};
use redup_config::Source;

#[tokio::test]
async fn required_module_rejects_a_missing_section() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    std::fs::write(
        directory.path().join("config.yaml"),
        "bootstrap:\n  rest: ~\n  grpc: ~\n",
    )
    .expect("the configuration file");
    let source = Source::directory(directory.path());
    let service = Service::new("trial", "0.0.0");
    let mut builder = Builder::new(&source, service).expect("the builder");
    let error = builder
        .add::<SqlModule>(SqlSetup::new())
        .await
        .expect_err("the sql section is required");
    assert!(
        error.to_string().contains("Sql") || error.to_string().contains("sql"),
        "{error}"
    );
}
