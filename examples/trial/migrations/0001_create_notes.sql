-- Заметки эталонной службы: таблица для проверки наката и запросов через пул.
CREATE TABLE notes (
    id BIGSERIAL PRIMARY KEY,
    body TEXT NOT NULL
);
