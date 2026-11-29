//! Проблема состояния.

use std::fmt;

/// Проблема: откуда она и в чём. Работа с непустым списком проблем — деградация, а не отдельная фаза.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Problem {
    source: String,
    message: String,
}

impl Problem {
    /// Проблема с источником — именем зависимости или меткой — и текстом на английском.
    pub fn new(source: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            source: source.into(),
            message: message.into(),
        }
    }

    /// Источник: имя зависимости или метка проблемы.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Текст на английском.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.source, self.message)
    }
}

#[cfg(test)]
mod tests {
    use super::Problem;

    #[test]
    fn text_is_source_and_message() {
        let problem = Problem::new("cache", "cache is unavailable");
        assert_eq!(problem.to_string(), "cache: cache is unavailable");
        assert_eq!(problem.source(), "cache");
        assert_eq!(problem.message(), "cache is unavailable");
    }
}
