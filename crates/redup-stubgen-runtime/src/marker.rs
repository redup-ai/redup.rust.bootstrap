//! Преобразования значений полей `[guid]` и `[hash128]`.
//!
//! Идентификатор хранится в контракте строкой, отпечаток — строкой или 16 байтами. Пустое
//! значение означает «не задан»: для идентификатора это `None`, для отпечатка — нулевой
//! [`Hash128::ZERO`]. Непустое значение неверного вида — [`MarkerError`].

use redup_primitives::Hash128;
use uuid::Uuid;

use crate::error::MarkerError;

/// Читает идентификатор из текста поля.
///
/// # Ошибки
///
/// Непустой текст не является идентификатором.
pub fn guid_from_text(value: &str) -> Result<Option<Uuid>, MarkerError> {
    if value.is_empty() {
        return Ok(None);
    }
    Uuid::parse_str(value)
        .map(Some)
        .map_err(|_| MarkerError::Guid(value.to_owned()))
}

/// Записывает идентификатор в текст поля: отсутствие — пустая строка.
pub fn guid_to_text(value: Option<Uuid>) -> String {
    value.map(|uuid| uuid.to_string()).unwrap_or_default()
}

/// Читает отпечаток из байтов поля: ровно 16 байт в порядке big-endian.
///
/// # Ошибки
///
/// Длина непустого значения не равна 16 байтам.
pub fn hash_from_bytes(value: &[u8]) -> Result<Hash128, MarkerError> {
    if value.is_empty() {
        return Ok(Hash128::ZERO);
    }
    let bytes: [u8; 16] = value
        .try_into()
        .map_err(|_| MarkerError::HashLength(value.len()))?;
    Ok(Hash128::from_bytes(bytes))
}

/// Записывает отпечаток в байты поля в порядке big-endian.
pub fn hash_to_bytes(value: Hash128) -> [u8; 16] {
    value.to_bytes()
}

/// Читает отпечаток из текста поля: 32 шестнадцатеричные цифры.
///
/// # Ошибки
///
/// Непустой текст не является отпечатком.
pub fn hash_from_text(value: &str) -> Result<Hash128, MarkerError> {
    if value.is_empty() {
        return Ok(Hash128::ZERO);
    }
    value
        .parse()
        .map_err(|_| MarkerError::HashText(value.to_owned()))
}

/// Записывает отпечаток в текст поля: 32 цифры в нижнем регистре.
pub fn hash_to_text(value: Hash128) -> String {
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::{
        guid_from_text, guid_to_text, hash_from_bytes, hash_from_text, hash_to_bytes, hash_to_text,
    };
    use crate::MarkerError;
    use redup_primitives::Hash128;
    use uuid::Uuid;

    #[test]
    fn empty_guid_is_absence() {
        assert_eq!(guid_from_text(""), Ok(None));
        assert_eq!(guid_to_text(None), "");
    }

    #[test]
    fn guid_round_trips_through_text() {
        let uuid = Uuid::parse_str("3f2504e0-4f89-41d3-9a0c-0305e82c3301").expect("the uuid");
        let text = guid_to_text(Some(uuid));
        assert_eq!(guid_from_text(&text), Ok(Some(uuid)));
    }

    #[test]
    fn malformed_guid_is_an_error() {
        assert_eq!(
            guid_from_text("not-a-uuid"),
            Err(MarkerError::Guid("not-a-uuid".to_owned()))
        );
    }

    #[test]
    fn empty_hash_is_zero() {
        assert_eq!(hash_from_bytes(&[]), Ok(Hash128::ZERO));
        assert_eq!(hash_from_text(""), Ok(Hash128::ZERO));
    }

    #[test]
    fn hash_round_trips_through_bytes_and_text() {
        let hash: Hash128 = "3f2504e04f8941d39a0c0305e82c3301"
            .parse()
            .expect("the hash");
        let bytes = hash_to_bytes(hash);
        assert_eq!(hash_from_bytes(&bytes), Ok(hash));
        let text = hash_to_text(hash);
        assert_eq!(text, "3f2504e04f8941d39a0c0305e82c3301");
        assert_eq!(hash_from_text(&text), Ok(hash));
    }

    #[test]
    fn malformed_hash_is_an_error() {
        assert_eq!(hash_from_bytes(&[1, 2, 3]), Err(MarkerError::HashLength(3)));
        assert_eq!(
            hash_from_text("xyz"),
            Err(MarkerError::HashText("xyz".to_owned()))
        );
    }
}
