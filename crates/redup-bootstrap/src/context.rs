//! Контекст создания модуля.

use redup_abstractions::Health;
use tokio_util::sync::CancellationToken;

use crate::apoptosis::Apoptosis;
use crate::dependency::{Dependencies, DependencyBuilder};

/// То, что модуль получает от инстанса при создании. Действует, пока выполняется точка создания.
pub struct Context<'a> {
    module: &'static str,
    health: Option<Health>,
    dependencies: &'a mut Dependencies,
    token: CancellationToken,
    apoptosis: Apoptosis,
}

impl<'a> Context<'a> {
    pub(crate) fn new(
        module: &'static str,
        dependencies: &'a mut Dependencies,
        token: CancellationToken,
        apoptosis: Apoptosis,
    ) -> Self {
        Self {
            module,
            health: None,
            dependencies,
            token,
            apoptosis,
        }
    }

    pub(crate) fn into_health(self) -> Option<Health> {
        self.health
    }

    /// Имя модуля.
    pub fn name(&self) -> &'static str {
        self.module
    }

    /// Здоровье модуля. Первый вызов создаёт дескриптор и регистрирует его в инстансе. Модуль без
    /// дескриптора считается работающим. Новый дескриптор сообщает фазу `Starting`.
    pub fn health(&mut self) -> Health {
        self.health.get_or_insert_with(Health::new).clone()
    }

    /// Токен модуля: под ним живёт его фоновая работа. Отменяется при остановке инстанса, после
    /// дренажа.
    pub fn token(&self) -> CancellationToken {
        self.token.clone()
    }

    /// Зарегистрировать зависимость от соседа.
    pub fn dependency(&mut self, name: impl Into<String>) -> DependencyBuilder<'_> {
        self.dependencies.builder(name)
    }

    /// Отчёт о нехватке памяти, которую не исправить.
    pub fn apoptosis(&self) -> Apoptosis {
        self.apoptosis.clone()
    }
}
