//! Сведения о приложении, доступные командам.

/// Имя, версия и описание утилиты.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppMeta {
    name: String,
    about: String,
    version: String,
}

impl AppMeta {
    /// Сведения об утилите.
    pub fn new(
        name: impl Into<String>,
        about: impl Into<String>,
        version: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            about: about.into(),
            version: version.into(),
        }
    }

    /// Имя утилиты.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Описание утилиты.
    pub fn about(&self) -> &str {
        &self.about
    }

    /// Версия утилиты.
    pub fn version(&self) -> &str {
        &self.version
    }
}
