//! Привязка служб к общему серверу: службы модулей, таблица методов и счётчики вызовов.

use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use tonic::body::Body;
use tower::Service;

use redup_stubgen_runtime::AuthMarker;

use crate::compression::CompressionSettings;
use crate::message_limits::MessageLimits;
use crate::method::{CallKind, Method};

/// Настройки сервера, действующие на все привязанные службы.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ServerSettings {
    /// Сжатие ответов и приём сжатых запросов.
    pub compression: CompressionSettings,
    /// Предел одновременных вызовов одной службы; `None` — без предела.
    pub concurrent_limit: Option<usize>,
    /// Пределы принимаемых и отправляемых сообщений.
    pub message_limits: MessageLimits,
}

/// Привязанная служба: имя, методы, модуль-владелец и счётчики.
#[derive(Debug, Clone)]
pub struct ServiceInfo {
    name: &'static str,
    module: &'static str,
    methods: &'static [Method],
    in_flight: Arc<AtomicU64>,
    limit: Option<Arc<Semaphore>>,
    limit_size: Option<usize>,
}

impl ServiceInfo {
    /// Полное имя gRPC-службы.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// Модуль, который привязал службу.
    pub fn module(&self) -> &'static str {
        self.module
    }

    /// Методы службы.
    pub fn methods(&self) -> &'static [Method] {
        self.methods
    }

    /// Сколько вызовов службы выполняется сейчас.
    pub fn running(&self) -> u64 {
        self.in_flight.load(Ordering::Relaxed)
    }

    /// Счётчик выполняющихся вызовов: граница запроса увеличивает его на время вызова.
    pub fn counter(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.in_flight)
    }

    /// Заданный предел одновременных вызовов.
    pub fn limit_size(&self) -> Option<usize> {
        self.limit_size
    }

    /// Занять место в пределе одновременных вызовов.
    ///
    /// # Ошибки
    ///
    /// [`LimitReached`] — предел исчерпан, вызов нужно отклонить.
    pub fn try_acquire(&self) -> Result<Option<OwnedSemaphorePermit>, LimitReached> {
        match &self.limit {
            None => Ok(None),
            Some(limit) => Arc::clone(limit)
                .try_acquire_owned()
                .map(Some)
                .map_err(|_| LimitReached),
        }
    }
}

/// Метод, к которому относится путь запроса.
#[derive(Debug, Clone, Copy)]
pub struct MethodInfo {
    /// Полный путь метода.
    pub path: &'static str,
    /// Вид вызова.
    pub kind: CallKind,
    /// Служба метода.
    pub service: &'static str,
}

/// Привязка служб к серверу. Создаётся инстансом до модулей; модули привязывают службы через
/// [`crate::Grpc`], а инстанс собирает из привязанного роутер.
#[derive(Clone)]
pub struct Binder {
    inner: Arc<Mutex<Inner>>,
    settings: ServerSettings,
}

struct Inner {
    routes: tonic::service::RoutesBuilder,
    services: HashMap<&'static str, ServiceInfo>,
    methods: HashMap<&'static str, MethodInfo>,
    descriptors: Vec<Vec<u8>>,
    http_routes: Vec<crate::HttpRoute>,
    openapi: Vec<crate::OpenApiDocument>,
    auth: Vec<AuthMarker>,
}

impl Binder {
    /// Пустая привязка с настройками `settings`.
    pub fn new(settings: ServerSettings) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                routes: tonic::service::Routes::builder(),
                services: HashMap::new(),
                methods: HashMap::new(),
                descriptors: Vec::new(),
                http_routes: Vec::new(),
                openapi: Vec::new(),
                auth: Vec::new(),
            })),
            settings,
        }
    }

    /// Привязать службу модуля `module`.
    ///
    /// # Ошибки
    ///
    /// Повторная привязка службы с тем же полным именем — ошибка сборки инстанса.
    pub fn bind_for<S>(&self, module: &'static str, service: S) -> Result<(), BindError>
    where
        S: crate::GrpcService
            + Service<http::Request<Body>, Response = http::Response<Body>, Error = Infallible>,
        S::Future: Send + 'static,
    {
        let name = S::NAME;
        let methods = S::METHODS;
        let descriptors = S::DESCRIPTORS;
        let http_routes = S::ROUTES;
        let openapi = S::OPENAPI;
        let service = service
            .configure(&self.settings.compression)
            .configure_limits(&self.settings.message_limits);
        let mut inner = lock(&self.inner);
        if inner.services.contains_key(name) {
            return Err(BindError(name));
        }
        if !descriptors.is_empty()
            && !inner
                .descriptors
                .iter()
                .any(|known| known.as_slice() == descriptors)
        {
            inner.descriptors.push(descriptors.to_vec());
        }
        inner.routes.add_service(service);
        inner.http_routes.extend_from_slice(http_routes);
        for marker in S::AUTH {
            if !inner.auth.contains(marker) {
                inner.auth.push(*marker);
            }
        }
        for document in openapi {
            if !inner
                .openapi
                .iter()
                .any(|known| known.name() == document.name())
            {
                inner.openapi.push(*document);
            }
        }
        for method in methods {
            inner.methods.insert(
                method.path(),
                MethodInfo {
                    path: method.path(),
                    kind: method.kind(),
                    service: name,
                },
            );
        }
        let limit = (module != "Bootstrap")
            .then_some(self.settings.concurrent_limit)
            .flatten()
            .map(|limit| Arc::new(Semaphore::new(limit)));
        inner.services.insert(
            name,
            ServiceInfo {
                name,
                module,
                methods,
                in_flight: Arc::new(AtomicU64::new(0)),
                limit,
                limit_size: (module != "Bootstrap")
                    .then_some(self.settings.concurrent_limit)
                    .flatten(),
            },
        );
        Ok(())
    }

    /// Сведения о привязанных службах.
    pub fn services(&self) -> Vec<ServiceInfo> {
        let mut services: Vec<ServiceInfo> = lock(&self.inner).services.values().cloned().collect();
        services.sort_by_key(|service| service.name);
        services
    }

    /// Сведения о службе по полному имени.
    pub fn service(&self, name: &str) -> Option<ServiceInfo> {
        lock(&self.inner).services.get(name).cloned()
    }

    /// Метод по полному пути запроса.
    pub fn method(&self, path: &str) -> Option<MethodInfo> {
        lock(&self.inner).methods.get(path).copied()
    }

    /// Служба, к которой относится путь запроса: имя до второго `/`.
    pub fn service_of(&self, path: &str) -> Option<ServiceInfo> {
        let rest = path.strip_prefix('/')?;
        let name = rest.split('/').next()?;
        self.service(name)
    }

    /// Сколько вызовов выполняется во всех службах модуля `module`.
    pub fn running_of(&self, module: &str) -> u32 {
        let inner = lock(&self.inner);
        let running: u64 = inner
            .services
            .values()
            .filter(|service| service.module == module)
            .map(|service| service.running())
            .sum();
        u32::try_from(running).unwrap_or(u32::MAX)
    }

    /// Все зарегистрированные наборы дескрипторов.
    pub fn descriptors(&self) -> Vec<Vec<u8>> {
        lock(&self.inner).descriptors.clone()
    }

    /// HTTP-маршруты привязанных служб в порядке привязки.
    pub fn http_routes(&self) -> Vec<crate::HttpRoute> {
        lock(&self.inner).http_routes.clone()
    }

    /// Документы OpenAPI пакетов привязанных служб.
    pub fn openapi_documents(&self) -> Vec<crate::OpenApiDocument> {
        lock(&self.inner).openapi.clone()
    }

    /// Маркеры аутентификации привязанных служб в порядке привязки.
    pub fn auth(&self) -> Vec<AuthMarker> {
        lock(&self.inner).auth.clone()
    }

    /// Забрать построенные маршруты. Повторный вызов даёт пустой маршрут.
    pub fn take_routes(&self) -> tonic::service::Routes {
        std::mem::take(&mut lock(&self.inner).routes).routes()
    }
}

/// Предел одновременных вызовов службы исчерпан.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitReached;

impl std::fmt::Display for LimitReached {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the concurrent requests limit is reached")
    }
}

impl std::error::Error for LimitReached {}

/// Служба с таким полным именем уже привязана.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BindError(pub &'static str);

impl std::fmt::Display for BindError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the gRPC service '{}' is bound twice", self.0)
    }
}

impl std::error::Error for BindError {}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
