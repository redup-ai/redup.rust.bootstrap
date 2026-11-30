//! Каталог инструментов MCP: команды утилиты и схемы их аргументов.
//!
//! Схема получается из той же структуры `clap`, что и разбор в терминале: имена и описания
//! аргументов берутся у `clap`, типы и значения перечислений — у `schemars`. Имена свойств схемы
//! совпадают с именами аргументов командной строки.

use std::sync::Arc;

use redup_cliar::CommandInfo;
use redup_cliar::casing::{to_camel_case, to_kebab_case};
use rmcp::model::{JsonObject, Tool};
use serde_json::Value;

/// Каталог инструментов.
pub(crate) struct Catalog {
    tools: Vec<Tool>,
}

impl Catalog {
    /// Собрать каталог по видимым командам приложения.
    pub(crate) fn build<'a>(commands: impl Iterator<Item = &'a CommandInfo>) -> Self {
        let tools = commands
            .filter(|info| info.visible && !info.protocol)
            .map(tool_for)
            .collect();
        Self { tools }
    }

    /// Инструменты каталога.
    pub(crate) fn tools(&self) -> &[Tool] {
        &self.tools
    }
}

/// Описание инструмента по команде.
fn tool_for(info: &CommandInfo) -> Tool {
    let schema = schema_for(info);
    let mut tool = Tool::default();
    tool.name = info.name.into();
    tool.description = Some(info.about.into());
    tool.input_schema = Arc::new(schema);
    tool
}

/// Схема аргументов команды.
fn schema_for(info: &CommandInfo) -> JsonObject {
    let mut root = match (info.schema)() {
        Value::Object(root) => root,
        _ => JsonObject::new(),
    };
    // Описание инструмента задаёт команда; заголовок и описание структуры аргументов в схеме лишние.
    root.remove("title");
    root.remove("description");
    let definitions = root.get("$defs").cloned().unwrap_or(Value::Null);
    let mut properties = match root.remove("properties") {
        Some(Value::Object(properties)) => properties,
        _ => JsonObject::new(),
    };
    let mut fields = JsonObject::new();
    let mut required = Vec::new();
    for argument in info.command.get_arguments() {
        let id = argument.get_id().as_str();
        if id == "help"
            || id == "version"
            || id.starts_with("no_")
            || argument
                .get_long()
                .is_some_and(|name| name.starts_with("no-"))
        {
            continue;
        }
        let name = argument
            .get_long()
            .map_or_else(|| to_kebab_case(id), str::to_owned);
        let Some(mut field) = properties
            .remove(id)
            .or_else(|| properties.remove(&name))
            .or_else(|| properties.remove(&to_kebab_case(id)))
        else {
            continue;
        };
        field = inline_reference(field, &definitions);
        if let Some(help) = argument.get_help() {
            field["description"] = Value::String(help.to_string());
        }
        camel_case_enum(&mut field);
        if let Some(default) = argument.get_default_values().first() {
            field["default"] = default_value(&field, &default.to_string_lossy());
        }
        if argument.is_required_set() {
            required.push(Value::String(name.clone()));
        }
        fields.insert(name, field);
    }
    for (name, field) in properties {
        fields.insert(to_kebab_case(&name), field);
    }
    root.remove("$defs");
    root.insert("type".to_owned(), Value::String("object".to_owned()));
    root.insert("properties".to_owned(), Value::Object(fields));
    root.insert("additionalProperties".to_owned(), Value::Bool(false));
    if required.is_empty() {
        root.remove("required");
    } else {
        root.insert("required".to_owned(), Value::Array(required));
    }
    root
}

/// Развернуть ссылку на определение схемы.
fn inline_reference(mut field: Value, definitions: &Value) -> Value {
    let Some(reference) = field.get("$ref").and_then(Value::as_str) else {
        return field;
    };
    let Some(name) = reference.strip_prefix("#/$defs/") else {
        return field;
    };
    let Some(Value::Object(definition)) = definitions.get(name) else {
        return field;
    };
    let mut resolved = definition.clone();
    if let Some(description) = field.get("description") {
        resolved.insert("description".to_owned(), description.clone());
    }
    field = Value::Object(resolved);
    field
}

/// Значения перечисления в схеме пишутся camelCase — как в справке и конфигурации.
fn camel_case_enum(field: &mut Value) {
    let Some(values) = field.get_mut("enum").and_then(Value::as_array_mut) else {
        return;
    };
    for value in values {
        if let Value::String(name) = value {
            *name = to_camel_case(name);
        }
    }
}

/// Значение по умолчанию в типе свойства схемы.
fn default_value(field: &Value, text: &str) -> Value {
    match field.get("type").and_then(Value::as_str) {
        Some("boolean") => text
            .parse::<bool>()
            .map(Value::Bool)
            .unwrap_or_else(|_| Value::String(text.to_owned())),
        Some("integer") => text
            .parse::<i64>()
            .map(|number| Value::Number(number.into()))
            .unwrap_or_else(|_| Value::String(text.to_owned())),
        Some("number") => text
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number)
            .unwrap_or_else(|| Value::String(text.to_owned())),
        _ => Value::String(text.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use clap::Command;
    use serde_json::Value;

    use super::Catalog;
    use redup_cliar::CommandInfo;

    #[derive(Debug, Clone, clap::ValueEnum, schemars::JsonSchema)]
    #[value(rename_all = "camelCase")]
    #[schemars(rename_all = "camelCase")]
    enum Mode {
        LowValue,
        HighValue,
    }

    #[derive(Debug, clap::Args, schemars::JsonSchema)]
    struct Sample {
        /// Level of work.
        #[arg(long, value_enum, default_value = "lowValue")]
        level: Mode,
        /// Number of items.
        #[arg(long)]
        count: Option<i32>,
        /// Required marker.
        #[arg(long, required = true)]
        must: String,
        /// Positional name.
        #[arg(default_value = "x")]
        name: String,
    }

    fn schema() -> Value {
        schemars::schema_for!(Sample).to_value()
    }

    fn info(name: &'static str, visible: bool, protocol: bool) -> CommandInfo {
        CommandInfo {
            name,
            about: "Sample command",
            command: <Sample as clap::Args>::augment_args(Command::new(name)),
            visible,
            protocol,
            schema,
        }
    }

    #[test]
    fn only_visible_commands_become_tools() {
        let commands = [
            info("one", true, false),
            info("two", false, false),
            info("three", true, true),
        ];
        let catalog = Catalog::build(commands.iter());
        assert_eq!(catalog.tools().len(), 1);
        assert_eq!(catalog.tools()[0].name, "one");
    }

    #[test]
    fn schema_uses_cli_names_and_types() {
        let commands = [info("one", true, false)];
        let catalog = Catalog::build(commands.iter());
        let schema = &catalog.tools()[0].input_schema;
        assert_eq!(schema["type"], "object");
        assert_eq!(schema["additionalProperties"], false);
        assert!(schema.get("title").is_none());
        assert!(schema.get("description").is_none());
        assert_eq!(schema["properties"]["level"]["type"], "string");
        assert_eq!(schema["properties"]["level"]["enum"][0], "lowValue");
        let count_types = schema["properties"]["count"]["type"]
            .as_array()
            .expect("optional type list");
        assert!(count_types.iter().any(|value| value == "integer"));
        assert!(count_types.iter().any(|value| value == "null"));
        assert_eq!(schema["properties"]["must"]["type"], "string");
        let required = schema["required"].as_array().expect("required list");
        assert!(required.iter().any(|value| value == "must"));
        assert!(!required.iter().any(|value| value == "name"));
    }
}
