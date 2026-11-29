//! Путь к узлу дерева конфигурации — им называются проблемы.

use std::fmt;

/// Шаг пути: поле раздела, ключ словаря или индекс элемента последовательности.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Part {
    /// Поле раздела или ключ словаря.
    Field(String),
    /// Индекс элемента последовательности.
    Index(usize),
}

/// Путь к узлу от корня конфигурации. Корень — пустой путь.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Path {
    steps: Vec<Part>,
}

impl Path {
    /// Путь корня.
    pub fn new() -> Self {
        Self::default()
    }

    /// Путь к полю раздела или к значению словаря по ключу.
    pub fn field(&self, name: &str) -> Self {
        self.step(Part::Field(name.to_owned()))
    }

    /// Путь к элементу последовательности.
    pub fn index(&self, index: usize) -> Self {
        self.step(Part::Index(index))
    }

    fn step(&self, part: Part) -> Self {
        let mut steps = self.steps.clone();
        steps.push(part);
        Self { steps }
    }

    /// Проверяет, что путь пуст: узел и есть корень.
    pub(crate) fn is_root(&self) -> bool {
        self.steps.is_empty()
    }
}

impl fmt::Display for Path {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (position, part) in self.steps.iter().enumerate() {
            match part {
                Part::Field(name) if plain_key(name) => {
                    if position > 0 {
                        f.write_str(".")?;
                    }
                    f.write_str(name)?;
                }
                Part::Field(name) => write!(f, "[{name:?}]")?,
                Part::Index(index) => write!(f, "[{index}]")?,
            }
        }
        Ok(())
    }
}

/// Ключ печатается как есть, если его нельзя спутать с путём: в нём нет точек, скобок и кавычек.
fn plain_key(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['.', '[', ']', '"', '\''])
        && !name.chars().any(char::is_whitespace)
}
