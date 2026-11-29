//! HTTP-пробы инфраструктуры: `/readyz`, `/livez` и их варианты.
//!
//! Внешний контракт проб (их используют пробы Kubernetes):
//!
//! | Путь | Метод | Ответ |
//! |---|---|---|
//! | `/readyz`, `/health`, `/healthz` | GET | фаза `Serving` → `200 Success`, иначе `503 Failed` |
//! | `/readyz/{имя}` | GET | по фазе модуля; неизвестное имя → `404 Not found` |
//! | `/livez`, `/livez/{имя}` | GET | всё, кроме `Failed` → `200 Success`; `Failed` → `503 Failed` |
//!
//! `HEAD` обслуживается тем же обработчиком, что и `GET`. Остальные методы
//! дают обычный ответ axum `405`, прочие пути — обычный `404`. Тип содержимого
//! всегда `text/plain; charset=utf-8`; перевода строки в конце тела нет.

use axum::Router;
use axum::extract::{FromRef, Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use redup_abstractions::Phase;

use crate::listener::SnapshotSource;
use crate::probes::probe_outcome::ProbeOutcome;
use crate::snapshot::Snapshot;

mod probe_outcome;
#[cfg(test)]
mod tests;

/// Тип содержимого всех ответов проб.
const CONTENT_TYPE: &str = "text/plain; charset=utf-8";

/// Роутер проб: пути и их синонимы. Состояние подставляет вызывающий.
///
/// `SnapshotSource` читает текущий снимок состояния инстанса; чтение выполняется на каждый
/// запрос, поэтому смена состояния сразу меняет ответы.
pub(crate) fn router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    SnapshotSource: FromRef<S>,
{
    Router::new()
        .route("/readyz", get(readiness))
        .route("/health", get(readiness))
        .route("/healthz", get(readiness))
        .route("/readyz/{name}", get(readiness_module))
        .route("/livez", get(liveness))
        .route("/livez/{name}", get(liveness_module))
}

/// Readiness инстанса: агрегированная готовность.
async fn readiness(State(source): State<SnapshotSource>) -> Response {
    let view = source();
    reply(ProbeOutcome::for_readiness(view.readiness()))
}

/// Readiness модуля по имени из пути.
///
/// Модули, у которых нет собственного здоровья, приходят в снимке уже с фазой,
/// назначенной им инстансом, — отвечают так же, как модули с собственным
/// здоровьем.
async fn readiness_module(
    State(source): State<SnapshotSource>,
    Path(name): Path<String>,
) -> Response {
    let view = source();
    reply(module_outcome(&view, &name, ProbeOutcome::for_readiness))
}

/// Liveness инстанса: процесс жив, пока не `Failed`.
async fn liveness(State(source): State<SnapshotSource>) -> Response {
    let view = source();
    reply(ProbeOutcome::for_liveness(view.liveness()))
}

/// Liveness модуля по имени из пути.
async fn liveness_module(
    State(source): State<SnapshotSource>,
    Path(name): Path<String>,
) -> Response {
    let view = source();
    reply(module_outcome(&view, &name, ProbeOutcome::for_liveness))
}

/// Итог по модулю: не найден → `404`, иначе фаза модуля через `gate`.
fn module_outcome(view: &Snapshot, name: &str, gate: fn(Phase) -> ProbeOutcome) -> ProbeOutcome {
    match view.modules().iter().find(|module| module.name() == name) {
        Some(module) => gate(module.phase()),
        None => ProbeOutcome::not_found(),
    }
}

/// Собрать ответ пробы: код, тип содержимого и точное тело.
fn reply(outcome: ProbeOutcome) -> Response {
    (
        outcome.status(),
        [(header::CONTENT_TYPE, CONTENT_TYPE)],
        outcome.body(),
    )
        .into_response()
}
