//! Позиционный адрес инстанса.

use redup_primitives::Address;

/// Адрес по умолчанию.
pub(crate) const DEFAULT_ADDRESS: &str = "127.0.0.1:4200";

/// Разобрать адрес для `clap`.
///
/// # Ошибки
///
/// Текст ошибки пригоден для показа пользователю.
pub(crate) fn parse_address(text: &str) -> Result<Address, String> {
    Address::parse(text).map_err(|error| error.to_string())
}
