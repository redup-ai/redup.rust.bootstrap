//! Документ OpenAPI контракта: имя пакета и готовый JSON.

/// Документ OpenAPI 3.1 одного пакета proto.
///
/// Готовит кодогенерация при сборке; сервер отдаёт его по `/openapi/{имя}.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OpenApiDocument {
    name: &'static str,
    json: &'static str,
}

impl OpenApiDocument {
    /// Документ пакета `name` с содержимым `json`.
    pub const fn new(name: &'static str, json: &'static str) -> Self {
        Self { name, json }
    }

    /// Имя контракта: полное имя пакета proto.
    pub const fn name(self) -> &'static str {
        self.name
    }

    /// JSON документа.
    pub const fn json(self) -> &'static str {
        self.json
    }
}
