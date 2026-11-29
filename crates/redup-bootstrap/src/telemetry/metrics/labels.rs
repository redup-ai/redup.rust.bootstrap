//! Метки метрик.

use prometheus_client::encoding::{EncodeLabel, EncodeLabelSet, LabelSetEncoder};

/// Набор меток: пары «имя — значение».
///
/// Канонический набор: пары отсортированы по имени, имена уникальны, `with` с уже имеющимся именем
/// заменяет значение. Поэтому одинаковые по смыслу наборы дают один ряд метрики.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Labels(Vec<(String, String)>);

impl Labels {
    /// Пустой набор.
    pub fn new() -> Self {
        Self(Vec::new())
    }

    /// Набор с добавленной меткой. Если имя уже есть, значение заменяется.
    pub fn with(mut self, name: &str, value: impl Into<String>) -> Self {
        let value = value.into();
        match self.0.binary_search_by(|pair| pair.0.as_str().cmp(name)) {
            Ok(index) => {
                if let Some(pair) = self.0.get_mut(index) {
                    pair.1 = value;
                }
            }
            Err(index) => self.0.insert(index, (name.to_owned(), value)),
        }
        self
    }

    /// Значение метки, если есть.
    pub fn get(&self, name: &str) -> Option<&str> {
        let index = self
            .0
            .binary_search_by(|pair| pair.0.as_str().cmp(name))
            .ok()?;
        self.0.get(index).map(|pair| pair.1.as_str())
    }

    /// Меток нет.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Имена меток в каноническом порядке.
    pub(crate) fn names(&self) -> Vec<&str> {
        self.0.iter().map(|pair| pair.0.as_str()).collect()
    }
}

impl EncodeLabelSet for Labels {
    fn encode(&self, encoder: &mut LabelSetEncoder<'_>) -> Result<(), std::fmt::Error> {
        for (name, value) in &self.0 {
            EncodeLabel::encode(&(name.as_str(), value.as_str()), encoder.encode_label())?;
        }
        Ok(())
    }
}
