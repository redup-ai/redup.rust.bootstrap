//! Место узла в источнике: файл со строкой или переменная окружения.

use std::rc::Rc;

use crate::problems::Origin;

/// Откуда взят узел прочитанного дерева. Копируется дёшево: имя источника лежит в общем владении.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Mark {
    /// Не из файла и не из окружения.
    Model,
    /// Файл и строка, считая с единицы.
    File(Rc<str>, usize),
    /// Переменная окружения.
    Env(Rc<str>),
}

impl Mark {
    /// То же место в виде, который выходит наружу.
    pub(crate) fn origin(&self) -> Origin {
        match self {
            Self::Model => Origin::Model,
            Self::File(name, line) => Origin::File {
                name: name.to_string(),
                line: *line,
            },
            Self::Env(name) => Origin::Environment {
                name: name.to_string(),
            },
        }
    }
}
