//! Разметка полей моделей `[guid]` и `[hash128]` из манифестов контрактов.
//!
//! Карта нужна схеме инструмента и записи JSON: отпечаток в контракте может храниться строкой
//! или 16 байтами, а агенту он всегда показывается шестнадцатеричной строкой.

use std::collections::HashMap;

use redup_stubgen_runtime::FieldFormatKind;

use crate::catalog::Binding;

/// Карта «сообщение → поле → разметка».
#[derive(Default)]
pub(crate) struct Formats {
    fields: HashMap<String, HashMap<String, FieldFormatKind>>,
}

impl Formats {
    /// Собирает карту со всех привязок каталога.
    pub(crate) fn from_bindings(bindings: &[Binding]) -> Self {
        let mut fields: HashMap<String, HashMap<String, FieldFormatKind>> = HashMap::new();
        for binding in bindings {
            for format in binding.formats {
                fields
                    .entry(normalize(format.message))
                    .or_default()
                    .insert(format.field.to_owned(), format.format);
            }
        }
        Self { fields }
    }

    /// Разметка поля `field` сообщения `message`.
    pub(crate) fn kind(&self, message: &str, field: &str) -> Option<FieldFormatKind> {
        self.fields
            .get(&normalize(message))
            .and_then(|fields| fields.get(field))
            .copied()
    }
}

/// Имя типа без ведущей точки: так его отдаёт пул дескрипторов.
fn normalize(message: &str) -> String {
    message.trim_start_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
    use redup_stubgen_runtime::{FieldFormat, FieldFormatKind, Tool};

    use super::Formats;
    use crate::catalog::Binding;

    static TOOLS: &[Tool] = &[];
    static FORMATS: &[FieldFormat] = &[
        FieldFormat {
            message: ".trial.Blob",
            field: "hash",
            format: FieldFormatKind::Hash128,
        },
        FieldFormat {
            message: ".trial.Blob",
            field: "id",
            format: FieldFormatKind::Guid,
        },
    ];

    #[test]
    fn lookup_ignores_the_leading_dot() {
        let bindings = [Binding {
            tools: TOOLS,
            formats: FORMATS,
            group: "trial".to_owned(),
        }];
        let formats = Formats::from_bindings(&bindings);
        assert_eq!(
            formats.kind("trial.Blob", "hash"),
            Some(FieldFormatKind::Hash128)
        );
        assert_eq!(
            formats.kind(".trial.Blob", "id"),
            Some(FieldFormatKind::Guid)
        );
        assert_eq!(formats.kind("trial.Other", "hash"), None);
    }
}
