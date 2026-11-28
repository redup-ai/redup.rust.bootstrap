//! Типы-значения платформы: запись значений, видимых снаружи.
//!
//! Одна и та же запись читается и пишется одним кодом — в конфигурации, в командной строке,
//! в журнале и в сообщениях.
//!
//! | Значение | Запись | Чтение и запись |
//! |---|---|---|
//! | Целое с суффиксом кратности | `13Mi`, `5k`, `0xFF` | [`parse_size`], [`format_size`] |
//! | Длительность | `5d4h`, `500ms`, `0s` | [`parse_duration`], [`format_duration`] |
//! | Адрес службы | `host:4200`, `https://host`, `[::1]:4200` | [`Address`] |
//! | Момент времени | `2026-11-28 17:35:04Z` | [`Timestamp`] |
//! | Отпечаток в 128 бит | `3f2504e04f8941d39a0c0305e82c3301` | [`Hash128`] |
//!
//! Для журнала и сообщений есть запись «для человека» с округлением: [`HumanCount`] превращает
//! счёт в `10.2KB`, а [`HumanDuration`] — длительность в `5h`.
//!
//! ```
//! use std::time::Duration;
//!
//! use redup_primitives::{Address, HumanCount, HumanDuration, Timestamp, parse_duration, parse_size};
//!
//! let size: u32 = parse_size("128Mi")?;
//! let timeout = parse_duration("15s")?;
//! let address = Address::parse("https://api.example.com")?;
//! let moment: Timestamp = "2026-11-28 17:35:04Z".parse()?;
//!
//! assert_eq!(size, 128 * 1024 * 1024);
//! assert_eq!(timeout, Duration::from_secs(15));
//! assert_eq!(address.port(), 443);
//! assert_eq!(moment.to_string(), "2026-11-28 17:35:04Z");
//! assert_eq!(size.to_human_bi(), "128MiB");
//! assert_eq!(timeout.to_delta_time(), "15s");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![deny(missing_docs)]
#![forbid(unsafe_code)]

mod address;
mod address_error;
mod duration;
mod duration_error;
mod hash128;
mod hash128_error;
mod human_count;
mod human_duration;
mod magnitude;
mod scheme;
mod size;
mod size_error;
mod timestamp;
mod timestamp_error;

pub use crate::address::Address;
pub use crate::address_error::AddressError;
pub use crate::duration::{format_duration, parse_duration};
pub use crate::duration_error::DurationError;
pub use crate::hash128::Hash128;
pub use crate::hash128_error::Hash128Error;
pub use crate::human_count::HumanCount;
pub use crate::human_duration::HumanDuration;
pub use crate::scheme::Scheme;
pub use crate::size::{format_size, parse_size};
pub use crate::size_error::SizeError;
pub use crate::timestamp::Timestamp;
pub use crate::timestamp_error::TimestampError;
