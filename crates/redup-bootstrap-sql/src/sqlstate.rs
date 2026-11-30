//! Коды состояния PostgreSQL, на которые опирается пакет.

/// Базы нет: сервер ответил, но каталога с таким именем нет.
pub(crate) const UNDEFINED_DATABASE: &str = "3D000";

/// База уже создана: гонка создателей между репликами.
pub(crate) const DUPLICATE_DATABASE: &str = "42P04";

/// Ошибка означает отсутствие базы.
pub(crate) fn is_undefined_database(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(database) if database.code().as_deref() == Some(UNDEFINED_DATABASE))
}

/// Ошибка означает, что база уже создана.
pub(crate) fn is_duplicate_database(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(database) if database.code().as_deref() == Some(DUPLICATE_DATABASE))
}
