//! Общие слои HTTP/1-поверхностей: предел тела, сжатие и предел одновременных запросов.

mod compression;
mod limit;
mod surface;

use axum::Router;
use axum::extract::DefaultBodyLimit;

pub use surface::{Http, HttpError};
pub(crate) use surface::{HttpSurfaces, Surface};

/// Предел тела HTTP-запроса на поверхностях инстанса.
///
/// Службы принимают документы и изображения телами в десятки мегабайт, а умолчание извлекателей
/// axum — 2 МиБ. Предел действует на извлекатели тела (`Json`, `Bytes`, `String`, `Form`);
/// потоковые обработчики читают тело сами.
const MAX_BODY: usize = 1024 * 1024 * 1024;

/// Оборачивает роутер HTTP-поверхности пределом тела, сжатием и пределом одновременных запросов.
pub(crate) fn wrap(router: Router, compression_threshold: u64, concurrent_limit: u32) -> Router {
    let router = router.layer(DefaultBodyLimit::max(MAX_BODY));
    let router = compression::layer(router, compression_threshold);
    limit::layer(router, concurrent_limit)
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::{Body, Bytes};
    use axum::http::{Request, StatusCode};
    use axum::routing::post;
    use tower::ServiceExt as _;

    use super::wrap;

    #[tokio::test]
    async fn a_large_http_body_is_accepted() {
        let router = wrap(
            Router::new().route(
                "/upload",
                post(|body: Bytes| async move { body.len().to_string() }),
            ),
            0,
            0,
        );
        let request = Request::builder()
            .method("POST")
            .uri("/upload")
            .body(Body::from(vec![7_u8; 3 * 1024 * 1024]))
            .expect("the request");
        let response = router.oneshot(request).await.expect("the response");
        assert_eq!(response.status(), StatusCode::OK);
    }
}
