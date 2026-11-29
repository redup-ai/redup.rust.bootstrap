//! Проблемы конфигурации. За один проход собираются все — с серьёзностью, источником и путём.

use std::fmt;

use crate::mark::Mark;
use crate::path::Path;

/// Насколько проблема серьёзна.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// Предупреждение: конфигурация принята.
    Warning,
    /// Ошибка: конфигурация отвергнута.
    Error,
}

/// Откуда пришла проблема.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// Не из файла и не из окружения: схема, умолчание, проверка.
    Model,
    /// Файл и строка в нём.
    File {
        /// Имя файла так, как оно задано источнику: `Configs/Http.yaml`.
        name: String,
        /// Строка, считая с единицы.
        line: usize,
    },
    /// Переменная окружения.
    Environment {
        /// Имя переменной.
        name: String,
    },
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Model => Ok(()),
            Self::File { name, line } => write!(f, "{name}:{line}"),
            Self::Environment { name } => write!(f, "environment variable {name}"),
        }
    }
}

/// О чём проблема.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Источник не годится: файл не читается или не разобрался как YAML, файлы конфликтуют.
    Source,
    /// Имя, которого нет среди полей раздела.
    UnknownName,
    /// Устаревшее поле, значение которого задано.
    Obsolete,
    /// Значение не читается или узел не той формы: скаляр вместо раздела и обратно.
    InvalidValue,
    /// Замечание проверки конфигурации.
    Validation,
    /// Строгость ослаблена переменной окружения.
    Strictness,
}

/// Одна проблема конфигурации.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Серьёзность.
    pub severity: Severity,
    /// Род проблемы.
    pub kind: Kind,
    /// Источник: файл со строкой или переменная окружения.
    pub origin: Origin,
    /// Путь к узлу, о котором идёт речь.
    pub path: Path,
    /// Текст на английском. Источник и путь в текст не входят: они выводятся отдельно.
    pub message: String,
    /// Похожие имена из числа полей раздела. Заполняется у проблемы об имени.
    pub similar: Vec<String>,
}

impl fmt::Display for Problem {
    /// Выводит `источник: путь: сообщение`; пустые источник и путь опускаются.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut head = false;
        if !matches!(self.origin, Origin::Model) {
            write!(f, "{}", self.origin)?;
            head = true;
        }
        if !self.path.is_root() {
            if head {
                f.write_str(": ")?;
            }
            write!(f, "{}", self.path)?;
            head = true;
        }
        if head {
            f.write_str(": ")?;
        }
        f.write_str(&self.message)?;
        if !self.similar.is_empty() {
            let similar: Vec<String> = self
                .similar
                .iter()
                .map(|name| format!("{name:?}"))
                .collect();
            write!(f, " (similar: {})", similar.join(", "))?;
        }
        Ok(())
    }
}

/// Все проблемы одного чтения конфигурации.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problems {
    items: Vec<Problem>,
    unknown_names: Severity,
}

impl Default for Problems {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            unknown_names: Severity::Error,
        }
    }
}

impl Problems {
    /// Пустой список; неизвестное имя — ошибка.
    pub fn new() -> Self {
        Self::default()
    }

    /// Пустой список; неизвестное имя — предупреждение.
    pub(crate) fn lenient() -> Self {
        Self {
            items: Vec::new(),
            unknown_names: Severity::Warning,
        }
    }

    /// Записывает проблему об имени, которого нет среди полей раздела.
    pub(crate) fn unknown_name(
        &mut self,
        mark: &Mark,
        path: Path,
        name: &str,
        similar: Vec<String>,
    ) {
        let severity = self.unknown_names;
        self.push(
            severity,
            Kind::UnknownName,
            mark,
            path,
            format!("unknown name {name:?}"),
            similar,
        );
    }

    /// Записывает ошибку.
    pub(crate) fn error(&mut self, kind: Kind, mark: &Mark, path: Path, message: String) {
        self.push(Severity::Error, kind, mark, path, message, Vec::new());
    }

    /// Записывает предупреждение.
    pub(crate) fn warning(&mut self, kind: Kind, mark: &Mark, path: Path, message: String) {
        self.push(Severity::Warning, kind, mark, path, message, Vec::new());
    }

    fn push(
        &mut self,
        severity: Severity,
        kind: Kind,
        mark: &Mark,
        path: Path,
        message: String,
        similar: Vec<String>,
    ) {
        let origin = mark.origin();
        self.items.push(Problem {
            severity,
            kind,
            origin,
            path,
            message,
            similar,
        });
    }

    /// Перечисляет проблемы в порядке появления.
    pub fn iter(&self) -> impl Iterator<Item = &Problem> {
        self.items.iter()
    }

    /// Отвечает, есть ли хотя бы одна ошибка.
    pub fn has_errors(&self) -> bool {
        self.items
            .iter()
            .any(|problem| problem.severity == Severity::Error)
    }

    /// Отвечает, пуст ли список.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Число проблем.
    pub fn len(&self) -> usize {
        self.items.len()
    }
}

impl fmt::Display for Problems {
    /// Выводит по проблеме на строку.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (position, problem) in self.items.iter().enumerate() {
            if position > 0 {
                f.write_str("\n")?;
            }
            write!(f, "{problem}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Problems {}

impl IntoIterator for Problems {
    type Item = Problem;
    type IntoIter = std::vec::IntoIter<Problem>;

    fn into_iter(self) -> Self::IntoIter {
        self.items.into_iter()
    }
}
