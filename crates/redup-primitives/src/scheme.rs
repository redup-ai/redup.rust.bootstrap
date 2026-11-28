//! Схема адреса службы.

/// Схема, с которой адрес записывается.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scheme {
    /// Без схемы: `host:4200`.
    None,
    /// Открытый текст: `http://host:4200`.
    Http,
    /// TLS: `https://host:443`.
    Https,
}
