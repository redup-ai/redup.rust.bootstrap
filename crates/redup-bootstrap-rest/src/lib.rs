//! Вызов методов gRPC по HTTP и спецификация OpenAPI.
//!
//! Транскодинг читает HTTP-маршруты из `google.api.http`, разбирает JSON в сообщения proto,
//! вызывает тот же gRPC-конвейер в процессе и переводит ответ или ошибку обратно в JSON.

#![deny(missing_docs)]
#![forbid(unsafe_code)]

mod call;
mod config;
mod error;
mod json;
mod request;
mod route;
mod router;

pub use crate::config::TranscodingConfig;
pub use crate::error::BuildError;
pub use crate::route::Conflict;
pub use crate::router::Transcoder;
