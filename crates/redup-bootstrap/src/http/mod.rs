//! Общие слои HTTP/1-поверхностей: сжатие и предел одновременных запросов.

mod compression;
mod limit;

use axum::Router;

/// Оборачивает роутер HTTP-поверхности сжатием и пределом.
pub(crate) fn wrap(router: Router, compression_threshold: u64, concurrent_limit: u32) -> Router {
    let router = compression::layer(router, compression_threshold);
    limit::layer(router, concurrent_limit)
}
