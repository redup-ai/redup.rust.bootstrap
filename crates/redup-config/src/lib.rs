//! Типизированная конфигурация: чтение из YAML и окружения, строгость, проверка и выгрузка с комментариями.
//!
//! Конфигурация — структура с полями-умолчаниями. Описание каждого поля — его doc-комментарий:
//! оно помогает читать ошибки и попадает в выгрузку.
//!
//! ```
//! use std::time::Duration;
//!
//! use redup_config::{Config, Source, load};
//!
//! /// Настройки хранилища.
//! #[derive(Debug, Clone, Default, PartialEq, Config)]
//! struct StorageConfig {
//!     /// Таймаут операции.
//!     timeout: Duration,
//!     /// Корневой каталог. Без него служба не стартует.
//!     #[config(required)]
//!     directory: Option<String>,
//!     /// Кэш. Отсутствует — модуль выключен.
//!     cache: Option<CacheConfig>,
//! }
//!
//! /// Настройки кэша.
//! #[derive(Debug, Clone, Default, PartialEq, Config)]
//! struct CacheConfig {
//!     /// Предельный размер кэша.
//!     limit: u64,
//! }
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! // Обязательному полю не задано значение: ошибка называет поле и повторяет его описание.
//! let source = Source::directory("configs");
//! let error = load::<StorageConfig>(&source)
//!     .err()
//!     .ok_or("the configuration is accepted")?;
//! assert_eq!(
//!     error.to_string(),
//!     "directory: the field is required, but the value is not set — Корневой каталог. Без него \
//!      служба не стартует."
//! );
//!
//! // Заданное значение — из файла или из окружения — снимает ошибку.
//! let source = Source::directory("configs").environment([
//!     ("Storage_Directory", "/var/lib"),
//!     ("Storage_Cache__Limit", "128Mi"),
//! ]);
//! let loaded = load::<StorageConfig>(&source)?;
//! assert_eq!(loaded.value.directory.as_deref(), Some("/var/lib"));
//! assert_eq!(loaded.value.timeout, Duration::ZERO);
//! assert_eq!(loaded.value.cache.as_ref().map(|cache| cache.limit), Some(128 * 1024 * 1024));
//! # Ok(())
//! # }
//! ```
//!
//! Структура получает [`Config`] макросом `#[derive(Config)]`, умолчания — реализацией `Default`.
//! Читает [`load`]; ошибки собираются все сразу — с файлом, строкой и путём к узлу. Выгружают
//! [`render_default`], [`render_sample`] и [`render`], общий файл нескольких конфигураций — [`Global`].
//! Обязательное поле — `Option<T>` с атрибутом `#[config(required)]`: без значения чтение оканчивается
//! ошибкой с описанием поля, а комментарий в выгрузке начинается с `[required]`.
//!
//! # Типы значений
//!
//! | Значение | Тип | Запись |
//! |---|---|---|
//! | Целое | `i32`, `i64`, `u16`, `u32`, `u64` | `13Mi`, `5k`, `0xFF` |
//! | Дробное | `f32`, `f64` | `0.5` |
//! | Логическое | `bool` | `true`, `false` |
//! | Текст | `String` | как есть |
//! | Длительность | `Duration` | `3h4m`, `0s` |
//! | Дата | `time::Date` | `2024.01.02` |
//! | Время суток | `time::Time` | `03:04:05` |
//! | Момент времени | `Timestamp` из `redup-primitives` | `2024-11-28 17:35:04Z` |
//! | Адрес службы | `Address` из `redup-primitives` | `host:4200` |
//! | Отпечаток в 128 бит | `Hash128` из `redup-primitives` | `3f2504e04f8941d39a0c0305e82c3301` |
//! | Идентификатор | `Uuid` из `uuid` | `01234567-89ab-cdef-0123-456789abcdef` |
//! | Массив байт | [`HexBytes`] | `DEADBEEF` |
//! | Перечисление | перечисление без данных с `#[derive(Config)]` | `readOnly` |
//! | Флаги | тип макроса `bitflags` и [`crate::flags!`] | `groupMap,docMeta` |
//! | Необязательное значение | `Option<T>` | `~` |
//! | Последовательность | `Vec<T>` | `[a, b]` |
//! | Словарь | `BTreeMap<String, T>` | `{a: 1}` |
//!
//! Функции [`field_of`], [`unknown_name`], [`section_entries`], [`deprecated_field`], [`read_enum`],
//! [`read_flags`], [`write_flags`], [`flag_variants`], [`first_flag`], [`required_is_missing`],
//! [`check_inner`] и типы
//! [`Raw`], [`Unbuilt`], [`Variant`], [`Extras`], [`Members`] — протокол узла: на них опирается код,
//! который выводит макрос. Автору конфигурации работать с ними напрямую не нужно.

mod config;
mod datetime;
mod env;
mod extensible;
mod flags;
mod hex_bytes;
mod mark;
mod names;
mod node;
mod path;
mod problems;
mod raw;
mod render;
mod scalar;
mod source;
mod status;
mod validate;
mod variant;
mod yaml;

pub use crate::config::Config;
pub use crate::extensible::{Checked, Extensible, ExtensibleConfig, ExtraSection, Extras, Opening};
pub use crate::flags::{first_flag, flag_variants, read_flags, write_flags};
pub use crate::hex_bytes::HexBytes;
pub use crate::names::{field_of, unknown_name};
pub use crate::node::{
    Field, Node, Shape, Unbuilt, check_inner, deprecated_field, read_enum, required_is_missing,
    section_entries,
};
pub use crate::path::Path;
pub use crate::problems::{Kind, Origin, Problem, Problems, Severity};
pub use crate::raw::{Raw, RawKey};
pub use crate::render::{Global, Members, render, render_default, render_sample};
pub use crate::source::{Loaded, Source, load};
pub use crate::status::status;
pub use crate::validate::Report;
pub use crate::variant::Variant;
pub use redup_config_derive::Config;
