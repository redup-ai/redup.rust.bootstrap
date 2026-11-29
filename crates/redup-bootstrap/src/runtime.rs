//! Стирание типа модуля: инстанс вызывает точки любого модуля одинаково.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crate::error::ModuleError;
use crate::module::Module;

/// Будущее значение без имени типа.
pub(crate) type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Точки запуска и остановки, вызываемые через `dyn`. Они возвращают будущие значения, владеющие
/// ссылкой на модуль, поэтому их можно выполнить в отдельной задаче.
pub(crate) trait Runtime: Send + Sync {
    /// Точка запуска.
    fn start(self: Arc<Self>) -> BoxFuture<'static, Result<(), ModuleError>>;

    /// Точка дренажа.
    fn drain(self: Arc<Self>) -> BoxFuture<'static, Result<(), ModuleError>>;

    /// Точка остановки.
    fn stop(self: Arc<Self>) -> BoxFuture<'static, Result<(), ModuleError>>;

    /// Справочные сведения модуля для страницы сведений.
    fn details(self: Arc<Self>) -> Vec<(String, String)>;
}

impl<M: Module> Runtime for M {
    fn start(self: Arc<Self>) -> BoxFuture<'static, Result<(), ModuleError>> {
        Box::pin(async move { Module::start(&*self).await })
    }

    fn drain(self: Arc<Self>) -> BoxFuture<'static, Result<(), ModuleError>> {
        Box::pin(async move { Module::drain(&*self).await })
    }

    fn stop(self: Arc<Self>) -> BoxFuture<'static, Result<(), ModuleError>> {
        Box::pin(async move { Module::stop(&*self).await })
    }

    fn details(self: Arc<Self>) -> Vec<(String, String)> {
        Module::details(&*self)
    }
}
