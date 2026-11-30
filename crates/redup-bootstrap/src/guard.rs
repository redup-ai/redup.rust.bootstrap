//! Проверки, которые модули ставят на входящие вызовы и HTTP-поверхности.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use axum::Router;
use axum::body::Body;
use http::Request;
use tonic::Status;

/// Проверка входящего gRPC-вызова.
///
/// Модуль интеграции ставит проверку через [`crate::Context::call_guard`]; граница запроса
/// выполняет её до метода службы. Проверка может дополнить расширения запроса — так обработчик
/// получает её результат (например, принципала) явной передачей.
#[async_trait::async_trait]
pub trait CallGuard: Send + Sync {
    /// Проверить вызов. `Ok(())` — пропустить, `Err` — ответить статусом.
    async fn guard(&self, request: &mut Request<Body>) -> Result<(), Status>;
}

/// Упорядоченный набор проверок входящего вызова.
#[derive(Clone, Default)]
pub(crate) struct CallGuards {
    inner: Arc<Mutex<Vec<Arc<dyn CallGuard>>>>,
}

impl CallGuards {
    /// Добавить проверку в конец набора.
    pub(crate) fn register(&self, guard: Arc<dyn CallGuard>) {
        lock(&self.inner).push(guard);
    }

    /// Снимок набора для границы запроса.
    pub(crate) fn all(&self) -> Vec<Arc<dyn CallGuard>> {
        lock(&self.inner).clone()
    }
}

/// Защита HTTP-поверхности интеграции.
///
/// Модуль-поставщик (например, аутентификация) ставит защиту под именем поверхности; модуль
/// интеграции забирает её из ядра и оборачивает свой роутер. Так интеграции не зависят друг от
/// друга: обе видят только контракт ядра.
pub trait SurfaceGuard: Send + Sync {
    /// Проверка работает в принудительном режиме: без неё изменяющие операции поверхности
    /// не публикуются.
    fn enforces(&self) -> bool;

    /// Обернуть роутер поверхности проверкой.
    fn protect(&self, router: Router) -> Router;
}

/// Реестр защит HTTP-поверхностей по именам.
#[derive(Clone, Default)]
pub(crate) struct SurfaceGuards {
    inner: Arc<Mutex<HashMap<&'static str, Arc<dyn SurfaceGuard>>>>,
}

impl SurfaceGuards {
    /// Поставить защиту поверхности `name`.
    ///
    /// # Ошибки
    ///
    /// [`SurfaceGuardError::Duplicate`] — защита с таким именем уже поставлена.
    pub(crate) fn register(
        &self,
        name: &'static str,
        guard: Arc<dyn SurfaceGuard>,
    ) -> Result<(), SurfaceGuardError> {
        let mut guards = lock(&self.inner);
        if guards.contains_key(name) {
            return Err(SurfaceGuardError::Duplicate(name));
        }
        guards.insert(name, guard);
        Ok(())
    }

    /// Защита поверхности `name`, если поставлена.
    pub(crate) fn get(&self, name: &str) -> Option<Arc<dyn SurfaceGuard>> {
        lock(&self.inner).get(name).cloned()
    }
}

/// Ошибка реестра защит поверхностей.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceGuardError {
    /// Защита с таким именем уже поставлена.
    Duplicate(&'static str),
}

impl std::fmt::Display for SurfaceGuardError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Duplicate(name) => {
                write!(formatter, "the surface guard '{name}' is registered twice")
            }
        }
    }
}

impl std::error::Error for SurfaceGuardError {}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
