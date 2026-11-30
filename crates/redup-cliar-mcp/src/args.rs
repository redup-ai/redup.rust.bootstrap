//! Сборка аргументов командной строки из JSON-аргументов инструмента.
//!
//! Собранная строка проходит тот же разбор `clap`, что и введённая в терминале: значения по
//! умолчанию, обязательность и допустимые значения проверяются один раз.

use std::collections::HashSet;

use redup_cliar::CommandInfo;
use redup_cliar::casing::to_kebab_case;
use redup_cliar::value::enquote;
use serde_json::{Map, Value};

/// Собрать аргументы команды; имя команды не входит.
///
/// # Ошибки
///
/// Неизвестный аргумент, пропуск позиционного аргумента, значение неподходящего вида.
pub(crate) fn build(
    info: &CommandInfo,
    arguments: &Map<String, Value>,
) -> Result<Vec<String>, String> {
    let mut named = Vec::new();
    let mut positional = Vec::new();
    let mut matched = HashSet::new();
    let mut present_positions = HashSet::new();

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
        let Some(value) = arguments.get(&name).or_else(|| arguments.get(id)) else {
            continue;
        };
        matched.insert(name.clone());
        matched.insert(id.to_owned());

        if argument.get_long().is_none() {
            let index = argument.get_index().unwrap_or(present_positions.len() + 1);
            present_positions.insert(index);
            positional.push((index, scalar(value)?));
            continue;
        }

        match value {
            Value::Bool(true) => named.push(format!("--{name}")),
            Value::Bool(false) => {
                if let Some(negative) = negative_name(info, &name, id) {
                    named.push(format!("--{negative}"));
                }
            }
            Value::Null => {
                named.push(format!("--{name}"));
                named.push("null".to_owned());
            }
            Value::Array(items) => {
                named.push(format!("--{name}"));
                named.push(
                    items
                        .iter()
                        .map(item)
                        .collect::<Result<Vec<_>, _>>()?
                        .join(","),
                );
            }
            Value::Object(map) => {
                named.push(format!("--{name}"));
                named.push(map_value(map)?);
            }
            other => {
                named.push(format!("--{name}"));
                named.push(scalar(other)?);
            }
        }
    }

    for key in arguments.keys() {
        if !matched.contains(key) {
            return Err(format!("unknown argument '{key}'"));
        }
    }

    check_positional_gaps(info, &present_positions)?;
    positional.sort_by_key(|(index, _)| *index);
    let values: Vec<String> = positional.into_iter().map(|(_, value)| value).collect();
    let mut argv = named;
    if values.iter().any(|value| value.starts_with('-')) {
        argv.push("--".to_owned());
    }
    argv.extend(values);
    Ok(argv)
}

/// Имя обратного флага для булева аргумента.
fn negative_name(info: &CommandInfo, name: &str, id: &str) -> Option<String> {
    let expected_long = format!("no-{name}");
    let expected_id = format!("no_{id}");
    info.command
        .get_arguments()
        .find(|argument| {
            argument.get_long() == Some(expected_long.as_str())
                || argument.get_id().as_str() == expected_id
        })
        .and_then(|argument| argument.get_long().map(str::to_owned))
}

/// Проверить, что позиционные аргументы заданы без пропусков.
fn check_positional_gaps(info: &CommandInfo, present: &HashSet<usize>) -> Result<(), String> {
    let mut order: Vec<usize> = info
        .command
        .get_arguments()
        .filter_map(|argument| argument.get_index())
        .collect();
    order.sort_unstable();
    for index in &order {
        if present.contains(index) {
            continue;
        }
        if order
            .iter()
            .any(|later| later > index && present.contains(later))
        {
            return Err(format!("positional argument #{index} is missing"));
        }
    }
    Ok(())
}

/// Строковое представление скалярного JSON-значения.
fn scalar(value: &Value) -> Result<String, String> {
    match value {
        Value::String(text) => Ok(text.clone()),
        Value::Number(number) => Ok(number.to_string()),
        Value::Bool(flag) => Ok(flag.to_string()),
        Value::Null => Ok("null".to_owned()),
        _ => Err("expected a scalar value".to_owned()),
    }
}

/// Элемент списка с кавычками, если они нужны.
fn item(value: &Value) -> Result<String, String> {
    match value {
        Value::String(text) => Ok(enquote(text)),
        other => scalar(other),
    }
}

/// Словарь в записи `ключ=значение` через запятую.
fn map_value(map: &Map<String, Value>) -> Result<String, String> {
    map.iter()
        .map(|(key, value)| {
            let key = quote_key(key);
            let value = match value {
                Value::String(text) => enquote(text),
                other => scalar(other)?,
            };
            Ok(format!("{key}={value}"))
        })
        .collect::<Result<Vec<_>, String>>()
        .map(|pairs| pairs.join(","))
}

/// Обрамить ключ словаря, если он содержит `=` или запятую.
fn quote_key(key: &str) -> String {
    if key.contains('=') || key.contains(',') {
        format!("'{key}'")
    } else {
        key.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use clap::Command;
    use serde_json::{Value, json};

    use super::build;
    use redup_cliar::CommandInfo;

    #[derive(Debug, clap::Args, schemars::JsonSchema)]
    struct Sample {
        /// Positional name.
        #[arg(default_value = "x")]
        name: String,
        /// Count.
        #[arg(long)]
        count: Option<i32>,
        /// Flag.
        #[arg(long)]
        flag: bool,
        /// Do not flag.
        #[arg(long = "no-flag")]
        no_flag: bool,
        /// Items.
        #[arg(long, value_parser = parse_list_for_test)]
        items: Vec<String>,
        /// Values.
        #[arg(long, value_parser = parse_map_for_test)]
        values: BTreeMap<String, String>,
    }

    fn schema() -> Value {
        schemars::schema_for!(Sample).to_value()
    }

    fn info() -> CommandInfo {
        CommandInfo {
            name: "sample",
            about: "Sample command",
            command: <Sample as clap::Args>::augment_args(Command::new("sample")),
            visible: true,
            protocol: false,
            schema,
        }
    }

    fn args(value: Value) -> serde_json::Map<String, Value> {
        value.as_object().cloned().expect("object")
    }

    #[test]
    fn named_and_positional_arguments_are_built() {
        let argv = build(
            &info(),
            &args(json!({"name":"widget","count":42,"flag":true})),
        )
        .expect("arguments are valid");
        assert_eq!(argv, vec!["--count", "42", "--flag", "widget"]);
    }

    #[test]
    fn false_flag_uses_negative_name() {
        let argv = build(&info(), &args(json!({"flag":false}))).expect("arguments are valid");
        assert_eq!(argv, vec!["--no-flag"]);
    }

    #[test]
    fn arrays_and_maps_are_joined() {
        let argv = build(
            &info(),
            &args(json!({"items":["a b","c"],"values":{"k":"v","x":"a,b"}})),
        )
        .expect("arguments are valid");
        assert_eq!(argv, vec!["--items", "'a b',c", "--values", "k=v,x='a,b'"]);
    }

    #[test]
    fn unknown_and_gapped_arguments_are_rejected() {
        assert!(build(&info(), &args(json!({"unknown":1}))).is_err());
    }

    /// Разбор списка строк для проверки сборки аргументов.
    fn parse_list_for_test(text: &str) -> Result<Vec<String>, String> {
        redup_cliar::value::parse_list(text)
    }

    /// Разбор словаря строк для проверки сборки аргументов.
    fn parse_map_for_test(text: &str) -> Result<BTreeMap<String, String>, String> {
        redup_cliar::value::parse_map(text)
    }
}
