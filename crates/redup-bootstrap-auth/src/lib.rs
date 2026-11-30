//! Аутентификация входящих запросов по JWT и OpenID Connect.
//!
//! Служба — Resource Server: проверка токена полностью офлайновая (подпись, срок, издатель,
//! аудитория), ключи издателя берутся из discovery/JWKS и кэшируются. Модуль проверяет вызовы
//! gRPC и транскодинга и ставит в ядро защиту HTTP-поверхностей `mcp` и `rest`; интеграция
//! забирает её через [`redup_bootstrap::Context::surface_guard`]. Инфраструктурная диагностика
//! REST анонимна всегда.
//!
//! Внутренняя служба подключает модуль необязательным — без секции `auth` проверки выключены:
//!
//! ```no_run
//! # async fn assemble(builder: &mut redup_bootstrap::Builder) -> Result<(), redup_bootstrap::Error> {
//! let auth = builder
//!     .optional::<redup_bootstrap_auth::AuthModule>(())
//!     .await?;
//! # let _ = auth;
//! # Ok(())
//! # }
//! ```
//!
//! Публичная служба добавляет модуль обязательным: потеря секции при деплое роняет старт,
//! а не поднимает службу без аутентификации (`builder.add::<AuthModule>(())`).
//!
//! Принципал передаётся явно: обработчик читает его из расширений запроса —
//! `request.extensions().get::<Principal>()`. Принципала без прав, но с подлинной просроченной
//! идентичностью, даёт [`ExpiredPrincipal`] на методе с опциональной аутентификацией.

#![deny(missing_docs)]
#![forbid(unsafe_code)]

mod config;
mod error;
mod guard;
mod http;
mod keys;
mod metrics;
mod module;
mod pattern;
mod principal;
mod reason;
mod rules;
mod state;
mod step_up;
mod surface;
mod token;

#[cfg(feature = "testing")]
pub mod testing;

pub use config::{AuthConfig, SurfacesConfig};
pub use error::AuthError;
pub use module::AuthModule;
pub use principal::{ExpiredPrincipal, Principal, require};
pub use reason::Reason;
pub use surface::{AuthSurface, SurfaceMode};
