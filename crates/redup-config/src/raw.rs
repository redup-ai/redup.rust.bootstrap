//! Прочитанное дерево: то, что получилось из источника, ещё без типов. Каждый источник даёт своё
//! дерево, и оно накладывается на значение конфигурации.

use crate::mark::Mark;

/// Узел прочитанного дерева.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raw {
    kind: Kind,
    mark: Mark,
}

/// Форма узла.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    /// `~` или `null`.
    Null,
    /// `{}`.
    EmptyMapping,
    /// `[]`.
    EmptySequence,
    /// Отображение; ключи в порядке чтения.
    Mapping(Vec<(RawKey, Raw)>),
    /// Последовательность; элементы в порядке чтения.
    Sequence(Vec<Raw>),
    /// Скаляр текстом.
    Scalar(String),
}

/// Ключ отображения: имя и место, где оно прочитано.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawKey {
    text: String,
    mark: Mark,
}

impl RawKey {
    /// Имя, как оно записано в источнике.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub(crate) fn new(text: impl Into<String>, mark: Mark) -> Self {
        Self {
            text: text.into(),
            mark,
        }
    }

    pub(crate) fn mark(&self) -> &Mark {
        &self.mark
    }
}

impl Raw {
    pub(crate) fn null(mark: Mark) -> Self {
        Self {
            kind: Kind::Null,
            mark,
        }
    }

    pub(crate) fn empty_mapping(mark: Mark) -> Self {
        Self {
            kind: Kind::EmptyMapping,
            mark,
        }
    }

    pub(crate) fn empty_sequence(mark: Mark) -> Self {
        Self {
            kind: Kind::EmptySequence,
            mark,
        }
    }

    pub(crate) fn mapping(entries: Vec<(RawKey, Raw)>, mark: Mark) -> Self {
        Self {
            kind: Kind::Mapping(entries),
            mark,
        }
    }

    pub(crate) fn sequence(items: Vec<Raw>, mark: Mark) -> Self {
        Self {
            kind: Kind::Sequence(items),
            mark,
        }
    }

    pub(crate) fn scalar(text: impl Into<String>, mark: Mark) -> Self {
        Self {
            kind: Kind::Scalar(text.into()),
            mark,
        }
    }

    pub(crate) fn mark(&self) -> &Mark {
        &self.mark
    }

    pub(crate) fn is_null(&self) -> bool {
        matches!(self.kind, Kind::Null)
    }

    /// Отвечает, пришёл ли узел из переменной окружения, а не из файла.
    pub(crate) fn is_from_environment(&self) -> bool {
        matches!(self.mark, Mark::Env(_))
    }

    /// Ключи и значения отображения; у `{}` — пустой список. Не отображение — `None`.
    pub fn entries(&self) -> Option<&[(RawKey, Raw)]> {
        match &self.kind {
            Kind::EmptyMapping => Some(&[]),
            Kind::Mapping(entries) => Some(entries),
            _ => None,
        }
    }

    /// Элементы последовательности целиком; у `[]` — пустой список. Отображение элементов
    /// по индексам, каким его задаёт окружение, здесь даёт `None`.
    pub(crate) fn items(&self) -> Option<&[Raw]> {
        match &self.kind {
            Kind::EmptySequence => Some(&[]),
            Kind::Sequence(items) => Some(items),
            _ => None,
        }
    }

    /// Отвечает, записан ли узел как `{}` или `[]`.
    pub(crate) fn is_empty(&self) -> bool {
        matches!(self.kind, Kind::EmptyMapping | Kind::EmptySequence)
    }

    /// Текст скаляра; не скаляр — `None`.
    pub(crate) fn text(&self) -> Option<&str> {
        match &self.kind {
            Kind::Scalar(text) => Some(text),
            _ => None,
        }
    }

    /// Название формы для сообщений: `null`, `{}`, `[]`, `a mapping`, `a sequence`, `a scalar`.
    pub(crate) fn describe(&self) -> &'static str {
        match &self.kind {
            Kind::Null => "null",
            Kind::EmptyMapping => "{}",
            Kind::EmptySequence => "[]",
            Kind::Mapping(_) => "a mapping",
            Kind::Sequence(_) => "a sequence",
            Kind::Scalar(_) => "a scalar",
        }
    }
}
