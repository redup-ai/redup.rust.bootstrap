//! Сериализация сообщений: точка расширения поверх байтового ядра пакета.

use std::fmt;
use std::marker::PhantomData;

use prost::Message;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::MqError;

/// Сериализация сообщения.
///
/// В комплекте — [`JsonSerializer`], [`ProtobufSerializer`] и [`RawSerializer`]. Собственный
/// сериализатор реализует тот же контракт и передаётся в типизированные публикацию и потребление.
pub trait MqSerializer<T>: Send + Sync {
    /// Content type публикуемых сообщений.
    fn content_type(&self) -> &'static str;

    /// Сериализовать значение.
    ///
    /// # Ошибки
    ///
    /// [`MqError::Serialize`] — значение не представлено в формате.
    fn serialize(&self, value: &T) -> Result<Vec<u8>, MqError>;

    /// Разобрать тело.
    ///
    /// # Ошибки
    ///
    /// [`MqError::Deserialize`] — тело не соответствует формату.
    fn deserialize(&self, body: &[u8]) -> Result<T, MqError>;
}

/// JSON с умолчаниями `serde_json`.
pub struct JsonSerializer<T> {
    marker: PhantomData<fn() -> T>,
}

impl<T> JsonSerializer<T> {
    /// JSON-сериализатор для типа `T`.
    pub fn new() -> Self {
        Self {
            marker: PhantomData,
        }
    }
}

impl<T> Default for JsonSerializer<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> fmt::Debug for JsonSerializer<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("JsonSerializer")
    }
}

impl<T: Serialize + DeserializeOwned + Send + Sync> MqSerializer<T> for JsonSerializer<T> {
    fn content_type(&self) -> &'static str {
        "application/json"
    }

    fn serialize(&self, value: &T) -> Result<Vec<u8>, MqError> {
        serde_json::to_vec(value).map_err(|error| MqError::Serialize {
            content_type: self.content_type().to_owned(),
            message: error.to_string(),
        })
    }

    fn deserialize(&self, body: &[u8]) -> Result<T, MqError> {
        serde_json::from_slice(body).map_err(|error| MqError::Deserialize {
            content_type: self.content_type().to_owned(),
            message: error.to_string(),
        })
    }
}

/// Protobuf через `prost`.
pub struct ProtobufSerializer<T> {
    marker: PhantomData<fn() -> T>,
}

impl<T> ProtobufSerializer<T> {
    /// Protobuf-сериализатор для сообщения `T`.
    pub fn new() -> Self {
        Self {
            marker: PhantomData,
        }
    }
}

impl<T> Default for ProtobufSerializer<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> fmt::Debug for ProtobufSerializer<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ProtobufSerializer")
    }
}

impl<T: Message + Default + Send + Sync> MqSerializer<T> for ProtobufSerializer<T> {
    fn content_type(&self) -> &'static str {
        "application/x-protobuf"
    }

    fn serialize(&self, value: &T) -> Result<Vec<u8>, MqError> {
        Ok(value.encode_to_vec())
    }

    fn deserialize(&self, body: &[u8]) -> Result<T, MqError> {
        T::decode(body).map_err(|error| MqError::Deserialize {
            content_type: self.content_type().to_owned(),
            message: error.to_string(),
        })
    }
}

/// Сырые байты без преобразования.
#[derive(Debug, Clone, Copy, Default)]
pub struct RawSerializer;

impl MqSerializer<Vec<u8>> for RawSerializer {
    fn content_type(&self) -> &'static str {
        "application/octet-stream"
    }

    fn serialize(&self, value: &Vec<u8>) -> Result<Vec<u8>, MqError> {
        Ok(value.clone())
    }

    fn deserialize(&self, body: &[u8]) -> Result<Vec<u8>, MqError> {
        Ok(body.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    use super::{JsonSerializer, MqSerializer, ProtobufSerializer, RawSerializer};
    use crate::error::MqError;

    #[derive(Debug, Deserialize, PartialEq, Serialize)]
    struct Note {
        id: u64,
        text: String,
    }

    #[test]
    fn json_round_trips_a_value() {
        let serializer = JsonSerializer::<Note>::new();
        let note = Note {
            id: 1,
            text: "hello".to_owned(),
        };
        let body = serializer.serialize(&note).expect("a body");
        assert_eq!(serializer.content_type(), "application/json");
        assert_eq!(serializer.deserialize(&body).expect("a value"), note);
        assert!(matches!(
            serializer.deserialize(b"not json"),
            Err(MqError::Deserialize { .. })
        ));
    }

    #[test]
    fn protobuf_round_trips_a_message() {
        #[derive(Clone, PartialEq, prost::Message)]
        struct Record {
            #[prost(uint64, tag = "1")]
            id: u64,
            #[prost(string, tag = "2")]
            text: String,
        }

        let serializer = ProtobufSerializer::<Record>::new();
        let record = Record {
            id: 7,
            text: "value".to_owned(),
        };
        let body = serializer.serialize(&record).expect("a body");
        assert_eq!(serializer.content_type(), "application/x-protobuf");
        assert_eq!(serializer.deserialize(&body).expect("a value"), record);
        assert!(matches!(
            serializer.deserialize(&[0xff]),
            Err(MqError::Deserialize { .. })
        ));
    }

    #[test]
    fn raw_bytes_stay_as_they_are() {
        let serializer = RawSerializer;
        let body = vec![1, 2, 3];
        assert_eq!(serializer.serialize(&body).expect("a body"), body);
        assert_eq!(serializer.deserialize(&body).expect("a value"), body);
        assert_eq!(serializer.content_type(), "application/octet-stream");
    }
}
