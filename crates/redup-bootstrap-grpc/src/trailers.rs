//! Трейлеры ответа, которые обработчик задаёт явно.
//!
//! `tonic` не даёт серверному обработчику добавить свои трейлеры к успешному ответу. Платформа
//! принимает их расширением ответа и дописывает в кадр трейлеров на границе запроса.

/// Дополнительные трейлеры ответа.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResponseTrailers {
    entries: Vec<(String, String)>,
}

impl ResponseTrailers {
    /// Трейлеры из пар «имя — значение».
    pub fn new(entries: Vec<(String, String)>) -> Self {
        Self { entries }
    }

    /// Пары «имя — значение» в порядке добавления.
    pub fn entries(&self) -> &[(String, String)] {
        &self.entries
    }

    /// Трейлеров нет.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::ResponseTrailers;

    #[test]
    fn entries_are_kept() {
        let trailers = ResponseTrailers::new(vec![("a".to_owned(), "b".to_owned())]);
        assert_eq!(trailers.entries(), &[("a".to_owned(), "b".to_owned())]);
        assert!(!trailers.is_empty());
        assert!(ResponseTrailers::default().is_empty());
    }
}
