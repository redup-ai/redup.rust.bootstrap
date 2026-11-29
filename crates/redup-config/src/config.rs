//! Именованная конфигурация и её разделы.

use crate::node::Node;

/// Раздел конфигурации: структура с полями-умолчаниями. Реализуется макросом `#[derive(Config)]`.
pub trait Config: Node + Default {
    /// Имя конфигурации — имя типа без суффикса `Config`. Даёт имя файла: `Configs/Http.yaml`.
    const NAME: &'static str;

    /// То же имя с маленькой первой буквы: ключ секции в общем `config.yaml`.
    const KEY: &'static str;

    /// Описание: первый абзац doc-комментария типа. У раздела без описания — пустая строка.
    const DOC: &'static str;
}
