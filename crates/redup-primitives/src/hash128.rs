//! Отпечаток в 128 бит: 16 байт или 32 шестнадцатеричные цифры.

use std::fmt;
use std::str::FromStr;

use crate::hash128_error::Hash128Error;

/// Число шестнадцатеричных цифр в записи отпечатка.
const DIGITS: usize = 32;

/// Отпечаток в 128 бит.
///
/// Запись — 32 шестнадцатеричные цифры в нижнем регистре: `3f2504e04f8941d39a0c0305e82c3301`.
/// При чтении регистр не важен и допускается префикс `0x`; цифр должно быть ровно 32 — короче
/// или длиннее ошибка. Байты идут в порядке big-endian: запись читается так же, как эти байты
/// при просмотре.
///
/// ```
/// # use redup_primitives::Hash128;
/// let hash: Hash128 = "3F2504E04F8941D39A0C0305E82C3301".parse()?;
/// assert_eq!(hash.to_string(), "3f2504e04f8941d39a0c0305e82c3301");
/// assert_eq!(Hash128::from(0xdead_beef).to_string(), "000000000000000000000000deadbeef");
/// assert_eq!(hash.to_bytes().len(), 16);
/// assert!(Hash128::ZERO.is_zero());
/// assert!("deadbeef".parse::<Hash128>().is_err());
/// # Ok::<(), redup_primitives::Hash128Error>(())
/// ```
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Hash128(u128);

impl Hash128 {
    /// Нулевой отпечаток. Означает «не задан».
    pub const ZERO: Self = Self(0);

    /// Собирает отпечаток из 16 байт в порядке big-endian.
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(u128::from_be_bytes(bytes))
    }

    /// Возвращает 16 байт в порядке big-endian.
    pub const fn to_bytes(self) -> [u8; 16] {
        self.0.to_be_bytes()
    }

    /// Проверяет, что отпечаток нулевой.
    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }
}

impl FromStr for Hash128 {
    type Err = Hash128Error;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let digits = text
            .strip_prefix("0x")
            .or_else(|| text.strip_prefix("0X"))
            .unwrap_or(text);
        if digits.len() != DIGITS {
            return Err(Hash128Error);
        }
        // 32 цифры — это ровно 128 бит: переполнения не бывает.
        let mut value: u128 = 0;
        for byte in digits.bytes() {
            let digit = char::from(byte).to_digit(16).ok_or(Hash128Error)?;
            value = value * 16 + u128::from(digit);
        }
        Ok(Self(value))
    }
}

impl fmt::Display for Hash128 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:032x}", self.0)
    }
}

impl fmt::Debug for Hash128 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Hash128({self})")
    }
}

impl From<u128> for Hash128 {
    fn from(value: u128) -> Self {
        Self(value)
    }
}

impl From<Hash128> for u128 {
    fn from(hash: Hash128) -> Self {
        hash.0
    }
}

#[cfg(test)]
mod tests {
    use super::{Hash128, Hash128Error};

    /// Читает отпечаток или сообщает ошибку чтения.
    fn read(text: &str) -> Hash128 {
        text.parse().expect(text)
    }

    #[test]
    fn reads_32_digits_ignoring_case() {
        let lower = read("3f2504e04f8941d39a0c0305e82c3301");
        let upper = read("3F2504E04F8941D39A0C0305E82C3301");
        assert_eq!(lower, upper);
        assert_eq!(u128::from(lower), 0x3f25_04e0_4f89_41d3_9a0c_0305_e82c_3301);
    }

    #[test]
    fn reads_leading_zeros_and_0x_prefix() {
        let ff = read("000000000000000000000000000000ff");
        assert_eq!(read("0x000000000000000000000000000000FF"), ff);
        assert_eq!(read("0X000000000000000000000000000000ff"), ff);
        assert_eq!(ff, Hash128::from(255_u128));
        assert_eq!(read("00000000000000000000000000000000"), Hash128::ZERO);
        assert_eq!(
            read("ffffffffffffffffffffffffffffffff"),
            Hash128::from(u128::MAX)
        );
    }

    #[test]
    fn rejects_malformed_text() {
        for text in [
            "",
            "0x",
            "0X",
            "xyz",
            " 3f2504e04f8941d39a0c0305e82c3301",
            "3f2504e04f8941d39a0c0305e82c3301 ",
            "3f2504e04f8941d39a0c0305e82c330g",
            "3f2504e04f8941d39a0c0305e82c3301-",
            "3f2504e04f8941d39a0c0305e82c33011",
            "000000000000000000000000000000000",
            // Нет ведущих нулей: цифр меньше 32.
            "0",
            "1f",
            "ff",
            "deadbeef",
            "0x1f",
            "000000000000000000000000000000f",
            "3f2504e04f8941d39a0c0305e82c330",
        ] {
            assert_eq!(text.parse::<Hash128>(), Err(Hash128Error), "read {text:?}");
        }
    }

    #[test]
    fn writes_32_lower_case_digits() {
        assert_eq!(
            Hash128::ZERO.to_string(),
            "00000000000000000000000000000000"
        );
        assert_eq!(
            Hash128::from_bytes([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]).to_string(),
            "000102030405060708090a0b0c0d0e0f"
        );
        assert_eq!(
            Hash128::from(u128::MAX).to_string(),
            "ffffffffffffffffffffffffffffffff"
        );
        assert_eq!(
            Hash128::from(0xdead_beef_cafe_babe).to_string(),
            "0000000000000000deadbeefcafebabe"
        );
    }

    #[test]
    fn converts_bytes_in_big_endian_order() {
        let bytes = [
            0x3f, 0x25, 0x04, 0xe0, 0x4f, 0x89, 0x41, 0xd3, 0x9a, 0x0c, 0x03, 0x05, 0xe8, 0x2c,
            0x33, 0x01,
        ];
        let hash = Hash128::from_bytes(bytes);
        assert_eq!(hash.to_string(), "3f2504e04f8941d39a0c0305e82c3301");
        assert_eq!(hash.to_bytes(), bytes);
        assert_eq!(read("3f2504e04f8941d39a0c0305e82c3301").to_bytes(), bytes);
        assert_eq!(hash.to_bytes()[0], 0x3f);
        assert_eq!(hash.to_bytes()[15], 0x01);
    }

    #[test]
    fn reads_its_own_writing() {
        let values = [0_u128, 1, 255, 256, u64::MAX as u128, 1 << 127, u128::MAX];
        for value in values {
            let text = Hash128::from(value).to_string();
            assert_eq!(text.len(), 32);
            assert_eq!(
                text.parse::<Hash128>().map(u128::from),
                Ok(value),
                "read back {text:?}"
            );
        }
    }

    #[test]
    fn zero_hash_is_the_unset_value() {
        assert!(Hash128::ZERO.is_zero());
        assert!(Hash128::default().is_zero());
        assert!(!read("00000000000000000000000000000001").is_zero());
        assert_eq!(
            format!("{:?}", Hash128::from(1_u128)),
            "Hash128(00000000000000000000000000000001)"
        );
    }
}
