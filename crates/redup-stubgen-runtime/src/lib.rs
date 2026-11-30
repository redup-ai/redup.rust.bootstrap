//! Исполнительная часть сгенерированного кода контрактов: типы маркеров и их преобразования.
//!
//! Генератор из [`redup-stubgen`] пишет код, который опирается на этот крейт: аксессоры
//! `[guid]` и `[hash128]`, битовые маски `[flag]`, признак `[dense]` и манифесты инструментов MCP.
//! Здесь же лежат типы, которые эти аксессоры возвращают, чтобы сгенерированному коду не нужны
//! были прямые зависимости на `uuid` и примитивы.
//!
//! [`redup-stubgen`]: https://docs.rs/redup-stubgen

#![deny(missing_docs)]
#![forbid(unsafe_code)]

mod auth;
mod dense;
mod error;
mod marker;
mod mcp;

pub use bitflags::bitflags;
pub use redup_primitives::Hash128;
pub use uuid::Uuid;

pub use crate::auth::{AuthKind, AuthMarker};
pub use crate::dense::Dense;
pub use crate::error::MarkerError;
pub use crate::marker::{
    guid_from_text, guid_to_text, hash_from_bytes, hash_from_text, hash_to_bytes, hash_to_text,
};
pub use crate::mcp::{FieldFormat, FieldFormatKind, Idempotency, ParamKind, Tool, ToolParam};
