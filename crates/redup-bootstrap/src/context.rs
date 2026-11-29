//! Контекст создания модуля.

use redup_abstractions::Health;
use redup_bootstrap_client::ClientFactory;
use redup_bootstrap_grpc::{Binder, Grpc};
use tokio_util::sync::CancellationToken;

use crate::apoptosis::Apoptosis;
use crate::dependency::{Dependencies, DependencyBuilder};
use crate::stopper::Stopper;
use crate::telemetry::Telemetry;
use crate::telemetry::load::Load;
use crate::telemetry::metrics::Meter;

/// То, чем инстанс делится с модулями: телеметрия, привязка gRPC и фабрика клиентов.
pub(crate) struct Platform<'a> {
    pub(crate) telemetry: &'a Telemetry,
    pub(crate) grpc: &'a Binder,
    pub(crate) clients: &'a ClientFactory,
}

/// То, что модуль получает от инстанса при создании. Действует, пока выполняется точка создания.
///
/// Счётчик метрик действует только в точке создания: инструменты создаются в ней и остаются у
/// модуля. Учёт нагрузки — дескриптор: его сохраняют на всё время жизни модуля.
pub struct Context<'a> {
    module: &'static str,
    health: Option<Health>,
    dependencies: &'a mut Dependencies,
    token: CancellationToken,
    apoptosis: Apoptosis,
    stopper: Stopper,
    platform: Platform<'a>,
}

impl<'a> Context<'a> {
    pub(crate) fn new(
        module: &'static str,
        dependencies: &'a mut Dependencies,
        token: CancellationToken,
        apoptosis: Apoptosis,
        stopper: Stopper,
        platform: Platform<'a>,
    ) -> Self {
        Self {
            module,
            health: None,
            dependencies,
            token,
            apoptosis,
            stopper,
            platform,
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

    /// Остановщик инстанса: штатная остановка (`stop`) и фатальная (`fatal`), когда продолжать
    /// работу опасно.
    pub fn stopper(&self) -> Stopper {
        self.stopper.clone()
    }

    /// Привязка gRPC-служб модуля. Служба привязывается в точке создания модуля: `bind` получает
    /// сервер службы, собранный кодогенерацией.
    pub fn grpc(&self) -> Grpc {
        Grpc::new(self.platform.grpc.clone(), self.module)
    }

    /// Фабрика клиентов к соседям: единственный способ создать клиент.
    pub fn clients(&self) -> &ClientFactory {
        self.platform.clients
    }

    /// Счётчик метрик: инструменты модуля создаются здесь, с префиксом службы.
    pub fn meter(&self) -> &Meter {
        self.platform.telemetry.meter()
    }

    /// Учёт нагрузки: время фоновой работы модуля попадает в `worker_load`.
    pub fn load(&self) -> Load {
        self.platform.telemetry.load()
    }
}
