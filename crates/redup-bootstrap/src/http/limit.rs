//! Предел одновременных HTTP-запросов: лишние получают 429, пробы не ограничиваются.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use tokio::sync::Semaphore;

/// Пути проб: они отвечают всегда, иначе выкат и перезапуск зависят от нагрузки.
const EXEMPT: &[&str] = &["/readyz", "/livez", "/health", "/healthz"];

/// Состояние слоя.
#[derive(Clone)]
struct Settings {
    permits: Arc<Semaphore>,
}

/// Добавляет предел к роутеру; ноль — без предела.
pub(super) fn layer(router: Router, limit: u32) -> Router {
    if limit == 0 {
        return router;
    }
    router.layer(axum::middleware::from_fn_with_state(
        Settings {
            permits: Arc::new(Semaphore::new(limit as usize)),
        },
        apply,
    ))
}

/// Пропускает запрос, если есть свободное место; иначе отвечает 429.
async fn apply(State(settings): State<Settings>, request: Request, next: Next) -> Response {
    if exempt(request.uri().path()) {
        return next.run(request).await;
    }
    let Ok(permit) = settings.permits.clone().try_acquire_owned() else {
        return (StatusCode::TOO_MANY_REQUESTS, "Too many requests").into_response();
    };
    let response = next.run(request).await;
    drop(permit);
    response
}

/// Проба или её модульный вариант — без ограничения.
fn exempt(path: &str) -> bool {
    EXEMPT
        .iter()
        .any(|prefix| path == *prefix || path.starts_with(&format!("{prefix}/")))
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::routing::get;
    use tower::ServiceExt as _;

    use super::layer;

    async fn slow() -> &'static str {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        "ok"
    }

    #[tokio::test]
    async fn extra_request_is_rejected_and_probe_is_exempt() {
        let router = layer(
            Router::new()
                .route("/slow", get(slow))
                .route("/readyz", get(|| async { "ok" })),
            1,
        );
        let first = router.clone().oneshot(request("/slow"));
        let second = router.clone().oneshot(request("/slow"));
        let probe = router.oneshot(request("/readyz"));
        let (first, second, probe) = tokio::join!(first, second, probe);
        assert_eq!(first.expect("first").status(), StatusCode::OK);
        assert_eq!(
            second.expect("second").status(),
            StatusCode::TOO_MANY_REQUESTS
        );
        assert_eq!(probe.expect("probe").status(), StatusCode::OK);
    }

    fn request(path: &str) -> Request<Body> {
        Request::builder()
            .uri(path)
            .body(Body::empty())
            .expect("request")
    }
}
