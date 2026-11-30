//! Манифест инструмента MCP, собранный из маркера `[mcp]` и комментариев контракта.

/// Вид значения параметра инструмента.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParamKind {
    /// Строка.
    String,
    /// Байты.
    Bytes,
    /// Логическое значение.
    Bool,
    /// Целое 32 бита со знаком.
    Int32,
    /// Целое 64 бита со знаком.
    Int64,
    /// Целое 32 бита без знака.
    Uint32,
    /// Целое 64 бита без знака.
    Uint64,
    /// Число одинарной точности.
    Float,
    /// Число двойной точности.
    Double,
    /// Идентификатор: строка в записи UUID.
    Guid,
    /// Отпечаток: 128-битное значение в шестнадцатеричной записи.
    Hash128,
    /// Перечисление: полное имя типа proto.
    Enum(&'static str),
    /// Сообщение: полное имя типа proto; так описывается неразложимый запрос.
    Message(&'static str),
}

/// Параметр инструмента MCP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ToolParam {
    /// Имя параметра в записи `snake_case`.
    pub name: &'static str,
    /// Описание для модели на английском языке.
    pub description: &'static str,
    /// Вид значения.
    pub kind: ParamKind,
    /// Значение повторяется.
    pub repeated: bool,
}

/// Уровень идемпотентности метода из опции `idempotency_level`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Idempotency {
    /// Опция не задана.
    Unknown,
    /// Метод не имеет побочных эффектов.
    NoSideEffects,
    /// Метод идемпотентен.
    Idempotent,
}

/// Разметка поля модели, влияющая на запись JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FieldFormatKind {
    /// Поле `[guid]`: строка в записи UUID.
    Guid,
    /// Поле `[hash128]`: шестнадцатеричная запись отпечатка.
    Hash128,
}

/// Поле модели с разметкой `[guid]` или `[hash128]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FieldFormat {
    /// Полное имя типа proto, начинающееся с точки.
    pub message: &'static str,
    /// Имя поля в proto.
    pub field: &'static str,
    /// Разметка поля.
    pub format: FieldFormatKind,
}

/// Инструмент MCP, объявленный маркером `[mcp]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Tool {
    /// Имя инструмента.
    pub name: &'static str,
    /// Описание для модели на английском языке.
    pub description: &'static str,
    /// Полный путь метода gRPC.
    pub method: &'static str,
    /// Полное имя типа запроса proto.
    pub request: &'static str,
    /// Полное имя типа ответа proto.
    pub response: &'static str,
    /// Параметры: поля запроса, если запрос раскладывается на простые поля.
    pub params: &'static [ToolParam],
    /// Запрос раскладывается на простые поля; иначе единственный параметр `request`.
    pub flattened: bool,
    /// Уровень идемпотентности метода.
    pub idempotency: Idempotency,
}
