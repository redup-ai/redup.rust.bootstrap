//! Инициализация зависимости.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crate::error::ModuleError;
use crate::init_policy::InitPolicy;

/// Тип функции инициализации: функция, которую можно вызывать повторно.
type Run =
    Arc<dyn Fn() -> Pin<Box<dyn Future<Output = Result<(), ModuleError>> + Send>> + Send + Sync>;

/// Инициализация зависимости: функция, которую двигатель может вызывать повторно.
///
/// Инициализация повторяется до успеха с паузой между проверками из настроек наблюдения.
/// Инициализация `once` выполняется до первого успеха, `each_reconnect` — ещё раз при каждом
/// восстановлении доступности соседа; в режиме наблюдения `once` обе ведут себя одинаково.
pub struct Init {
    run: Run,
    policy: InitPolicy,
}

impl Init {
    /// Инициализация, выполняемая один раз, до первого успеха.
    pub fn once<F, Fut>(run: F) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), ModuleError>> + Send + 'static,
    {
        Self::with_policy(run, InitPolicy::Once)
    }

    /// Инициализация, повторяемая при каждом восстановлении доступности соседа.
    pub fn each_reconnect<F, Fut>(run: F) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), ModuleError>> + Send + 'static,
    {
        Self::with_policy(run, InitPolicy::OnEachReconnect)
    }

    /// Политика выполнения инициализации.
    pub(crate) fn policy(&self) -> InitPolicy {
        self.policy
    }

    /// Запустить инициализацию один раз.
    pub(crate) async fn execute(&self) -> Result<(), ModuleError> {
        (self.run)().await
    }

    /// Общая конструкция для обеих политик.
    fn with_policy<F, Fut>(run: F, policy: InitPolicy) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), ModuleError>> + Send + 'static,
    {
        Self {
            run: Arc::new(move || Box::pin(run())),
            policy,
        }
    }
}

impl std::fmt::Debug for Init {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Init")
            .field("policy", &self.policy)
            .finish()
    }
}
