//! Комментарии контракта из `SourceCodeInfo`: ведущий и хвостовой у каждой сущности.

use std::collections::HashMap;

use prost_types::{FileDescriptorProto, SourceCodeInfo};

/// Индексы полей в путях `SourceCodeInfo`.
pub(crate) mod path {
    /// Сообщение: `FileDescriptorProto.message_type`.
    pub(crate) const MESSAGE: i32 = 4;
    /// Поле сообщения: `DescriptorProto.field`.
    pub(crate) const FIELD: i32 = 2;
    /// Вложенное сообщение: `DescriptorProto.nested_type`.
    pub(crate) const NESTED_MESSAGE: i32 = 3;
    /// Вложенное перечисление: `DescriptorProto.enum_type`.
    pub(crate) const NESTED_ENUM: i32 = 4;
    /// Перечисление: `FileDescriptorProto.enum_type`.
    pub(crate) const ENUM: i32 = 5;
    /// Значение перечисления: `EnumDescriptorProto.value`.
    pub(crate) const ENUM_VALUE: i32 = 2;
    /// Служба: `FileDescriptorProto.service`.
    pub(crate) const SERVICE: i32 = 6;
    /// Метод службы: `ServiceDescriptorProto.method`.
    pub(crate) const METHOD: i32 = 2;
}

/// Комментарий сущности.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Comment {
    /// Комментарий перед объявлением.
    pub(crate) leading: String,
    /// Комментарий в конце строки объявления.
    pub(crate) trailing: String,
}

impl Comment {
    /// Текст для документации или описания: строки без отступа по краям, через перевод строки.
    pub(crate) fn text(&self) -> String {
        let mut lines: Vec<&str> = self
            .leading
            .lines()
            .chain(self.trailing.lines())
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        lines.dedup();
        lines.join("\n")
    }
}

/// Комментарии файла по путям `SourceCodeInfo`.
#[derive(Debug, Clone, Default)]
pub(crate) struct Index {
    comments: HashMap<Vec<i32>, Comment>,
}

impl Index {
    /// Собирает комментарии файла `file`.
    pub(crate) fn of(file: &FileDescriptorProto) -> Self {
        let mut comments = HashMap::new();
        if let Some(SourceCodeInfo { location }) = &file.source_code_info {
            for place in location {
                let leading = place.leading_comments.clone().unwrap_or_default();
                let trailing = place.trailing_comments.clone().unwrap_or_default();
                if leading.is_empty() && trailing.is_empty() {
                    continue;
                }
                comments.insert(place.path.clone(), Comment { leading, trailing });
            }
        }
        Self { comments }
    }

    /// Комментарий сущности по пути `path`.
    pub(crate) fn get(&self, path: &[i32]) -> Comment {
        self.comments.get(path).cloned().unwrap_or_default()
    }
}
