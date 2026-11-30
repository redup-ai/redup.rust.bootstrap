//! Тестовый инстанс: сборка и запуск в процессе на свободных портах.

use std::net::SocketAddr;

use redup_bootstrap::{Builder, Instance, Link, Module, Service};
use redup_config::Source;

use crate::error::TestkitError;

/// Сборка тестового инстанса по конфигурации из строки.
pub struct TestBuilder {
    builder: Builder,
    directory: tempfile::TempDir,
}

impl TestBuilder {
    /// Добавить модуль, как это делает сборка службы.
    ///
    /// # Ошибки
    ///
    /// [`TestkitError::Bootstrap`] — модуль не создался.
    pub async fn add<M: Module>(&mut self, args: M::Args) -> Result<Link<M>, TestkitError> {
        Ok(self.builder.add::<M>(args).await?)
    }

    /// Добавить модуль, включённый только при наличии его секции конфигурации.
    ///
    /// # Ошибки
    ///
    /// [`TestkitError::Bootstrap`] — модуль не создался.
    pub async fn optional<M: Module>(&mut self, args: M::Args) -> Result<Link<M>, TestkitError> {
        Ok(self.builder.optional::<M>(args).await?)
    }

    /// Завершить сборку; запуск — [`TestInstance::start`].
    pub fn build(self) -> TestInstance {
        TestInstance {
            instance: self.builder.build(),
            _directory: self.directory,
        }
    }
}

/// Инстанс службы, поднятый внутри проверки.
pub struct TestInstance {
    instance: Instance,
    _directory: tempfile::TempDir,
}

impl TestInstance {
    /// Собрать инстанс с конфигурацией `config` из строки.
    ///
    /// Конфигурация записывается во временный каталог и читается как `config.yaml`.
    ///
    /// # Ошибки
    ///
    /// [`TestkitError::Io`] — временный каталог не создался; [`TestkitError::Bootstrap`] —
    /// конфигурация не прочиталась или платформа не собралась.
    pub fn builder(config: &str) -> Result<TestBuilder, TestkitError> {
        let directory = tempfile::tempdir()?;
        std::fs::write(directory.path().join("config.yaml"), config)?;
        let source = Source::directory(directory.path());
        let builder = Builder::new(&source, Service::new("testkit", env!("CARGO_PKG_VERSION")))?;
        Ok(TestBuilder { builder, directory })
    }

    /// Запустить слушатели и модули.
    ///
    /// # Ошибки
    ///
    /// [`TestkitError::Bootstrap`] — инстанс не запустился.
    pub async fn start(&mut self) -> Result<(), TestkitError> {
        Ok(self.instance.start().await?)
    }

    /// Готовый инстанс.
    pub fn instance(&self) -> &Instance {
        &self.instance
    }

    /// Готовый инстанс для управления.
    pub fn instance_mut(&mut self) -> &mut Instance {
        &mut self.instance
    }

    /// Адрес REST-слушателя, если он поднят.
    pub fn address(&self) -> Option<SocketAddr> {
        self.instance.address()
    }

    /// Адрес gRPC-слушателя, если он поднят.
    pub fn grpc_address(&self) -> Option<SocketAddr> {
        self.instance.grpc_address()
    }

    /// Остановить инстанс и дождаться остановки.
    pub async fn stop(&mut self) {
        self.instance.stop().await;
    }
}
