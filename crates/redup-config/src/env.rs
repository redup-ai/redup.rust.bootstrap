//! Переменные окружения. Имя `Имя__Раздел__Ключ` адресует узел, значение задаёт его. Переменные
//! накладываются на конфигурацию по одной, в порядке, где числа сравниваются как числа.

use crate::mark::Mark;
use crate::names::same_name;
use crate::path::Path;
use crate::problems::{Kind, Problems};
use crate::raw::{Raw, RawKey};
use crate::source::Environment;

/// Имя переменной, которая превращает ошибку о неизвестном имени в предупреждение.
pub(crate) const LENIENT_UNKNOWN_NAMES: &str = "REDUP_CONFIG_UNKNOWN_NAMES";

/// Значение, которое включает ослабление.
pub(crate) const LENIENT_VALUE: &str = "warn";

/// Переменная окружения, принадлежащая конфигурации: имя, значение и путь к узлу.
pub(crate) struct Variable {
    /// Полное имя переменной.
    pub name: String,
    value: String,
    parts: Vec<String>,
}

/// Отбирает переменные конфигурации `config_name` и расставляет их по порядку наложения. Чужие
/// переменные пропускаются молча; своя с испорченным именем даёт ошибку и тоже пропускается.
pub(crate) fn select(
    config_name: &str,
    environment: &Environment,
    problems: &mut Problems,
) -> Vec<Variable> {
    let mut own: Vec<(String, String)> = Vec::new();
    for (name, value) in environment.pairs() {
        if own_name(&name, config_name).is_none() {
            continue;
        }
        match value.to_str() {
            Some(text) => own.push((name, text.to_owned())),
            None => {
                let message = "the value is not valid UTF-8".to_owned();
                problems.error(Kind::Source, &Mark::Env(name.into()), Path::new(), message);
            }
        }
    }
    own.sort_by_key(|(name, _)| stroke(name));
    let mut variables = Vec::new();
    for (name, value) in own {
        let rest = own_name(&name, config_name).unwrap_or_default();
        let parts = match split(rest) {
            Ok(parts) => parts,
            Err(message) => {
                problems.error(
                    Kind::Source,
                    &Mark::Env(name.clone().into()),
                    Path::new(),
                    message,
                );
                continue;
            }
        };
        variables.push(Variable { name, value, parts });
    }
    variables
}

/// Отвечает, включено ли ослабление строгости неизвестных имён.
pub(crate) fn lenient(environment: &Environment) -> bool {
    environment
        .pairs()
        .iter()
        .any(|(name, value)| name == LENIENT_UNKNOWN_NAMES && value.to_str() == Some(LENIENT_VALUE))
}

/// Часть имени после `{Имя}_`, если переменная принадлежит конфигурации. Имя конфигурации в переменной
/// может отличаться регистром первой буквы; остальное различие молча оставляет переменную чужой.
fn own_name<'a>(name: &'a str, config_name: &str) -> Option<&'a str> {
    let (head, rest) = name.split_once('_')?;
    same_name(head, config_name).then_some(rest)
}

/// Делит остаток имени на уровни по `__`. Уровень не пуст и не содержит одиночного подчёркивания.
fn split(rest: &str) -> Result<Vec<String>, String> {
    const AFTER_CONFIG: &str = "a field name is expected right after the name of the configuration; levels are separated by `__`";
    if rest.is_empty() || rest.starts_with('_') {
        return Err(AFTER_CONFIG.to_owned());
    }
    let mut parts = Vec::new();
    for part in rest.split("__") {
        if part.is_empty() {
            return Err("a field name is expected between `__`".to_owned());
        }
        if part.contains('_') {
            return Err(format!(
                "a single underscore inside {part:?} is not allowed: levels are separated by `__`"
            ));
        }
        parts.push(part.to_owned());
    }
    Ok(parts)
}

/// Дерево из одной переменной: вложенные отображения по уровням имени и значение узла.
pub(crate) fn tree(variable: &Variable) -> Raw {
    let mark = Mark::Env(variable.name.clone().into());
    let mut node = value(&variable.value, mark.clone());
    for part in variable.parts.iter().rev() {
        node = Raw::mapping(vec![(RawKey::new(part, mark.clone()), node)], mark.clone());
    }
    node
}

/// Значение переменной: `~` и `null` обнуляют, `{}` и `[]` дают пустые отображение и последовательность.
fn value(text: &str, mark: Mark) -> Raw {
    match text {
        "~" | "null" => Raw::null(mark),
        "{}" => Raw::empty_mapping(mark),
        "[]" => Raw::empty_sequence(mark),
        _ => Raw::scalar(text, mark),
    }
}

/// Кусок имени: либо число, либо текст.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Run {
    Text(String),
    Number(u64),
}

/// Разбивает имя на куски так, чтобы числа сравнивались как числа: `__2` идёт раньше `__10`.
fn stroke(name: &str) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut text = String::new();
    let mut digits = String::new();
    for character in name.chars() {
        if character.is_ascii_digit() {
            flush(&mut runs, &mut text);
            digits.push(character);
        } else {
            flush(&mut runs, &mut digits);
            text.push(character);
        }
    }
    flush(&mut runs, &mut text);
    flush(&mut runs, &mut digits);
    runs
}

/// Переносит накопленный кусок в список и очищает его.
fn flush(runs: &mut Vec<Run>, buffer: &mut String) {
    if buffer.is_empty() {
        return;
    }
    let run = match buffer.parse::<u64>() {
        Ok(number) => Run::Number(number),
        Err(_) => Run::Text(std::mem::take(buffer)),
    };
    runs.push(run);
    buffer.clear();
}

#[cfg(test)]
mod tests {
    use super::{LENIENT_UNKNOWN_NAMES, lenient, select, split, stroke, tree};
    use crate::mark::Mark;
    use crate::problems::{Kind, Origin, Problems};
    use crate::source::Environment;

    fn environment(pairs: &[(&str, &str)]) -> Environment {
        Environment::Given(
            pairs
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
        )
    }

    fn select_in(pairs: &[(&str, &str)]) -> (Vec<super::Variable>, Problems) {
        let mut problems = Problems::new();
        let variables = select("Http", &environment(pairs), &mut problems);
        (variables, problems)
    }

    fn names(variables: &[super::Variable]) -> Vec<String> {
        variables
            .iter()
            .map(|variable| variable.name.clone())
            .collect()
    }

    #[test]
    fn own_variables_are_taken_by_first_letter_case_insensitive_prefix() {
        let (variables, problems) = select_in(&[
            ("Http_Port", "1"),
            ("http_Port", "2"),
            ("HTTP_Port", "3"),
            ("Https_Port", "4"),
            ("Other_Http_Port", "5"),
            (LENIENT_UNKNOWN_NAMES, "warn"),
        ]);
        assert!(problems.is_empty(), "{problems}");
        assert_eq!(names(&variables), ["Http_Port", "http_Port"]);
        assert!(lenient(&environment(&[(LENIENT_UNKNOWN_NAMES, "warn")])));
        assert!(!lenient(&environment(&[(LENIENT_UNKNOWN_NAMES, "strict")])));
    }

    #[test]
    fn broken_names_are_errors_with_the_variable_named() {
        let (variables, problems) = select_in(&[
            ("Http__Port", "1"),
            ("Http_Port_x", "2"),
            ("Http_", "3"),
            ("Http_Sec__", "4"),
        ]);
        assert!(variables.is_empty());
        let shown: Vec<String> = problems.iter().map(|problem| problem.to_string()).collect();
        assert_eq!(
            shown,
            [
                "environment variable Http_: a field name is expected right after the name of the configuration; levels are separated by `__`",
                "environment variable Http_Port_x: a single underscore inside \"Port_x\" is not allowed: levels are separated by `__`",
                "environment variable Http_Sec__: a field name is expected between `__`",
                "environment variable Http__Port: a field name is expected right after the name of the configuration; levels are separated by `__`",
            ]
        );
        assert!(
            matches!(problems.iter().next(), Some(problem) if problem.kind == Kind::Source
            && matches!(&problem.origin, Origin::Environment { name } if name == "Http_"))
        );
    }

    #[test]
    fn numbers_are_compared_as_numbers() {
        let (variables, problems) = select_in(&[
            ("Http_Tags__10", "j"),
            ("Http_Tags__2", "b"),
            ("Http_Host", "h"),
            ("Http_Tags__1", "a"),
        ]);
        assert!(problems.is_empty(), "{problems}");
        assert_eq!(
            names(&variables),
            ["Http_Host", "Http_Tags__1", "Http_Tags__2", "Http_Tags__10"]
        );
        assert!(stroke("a9z") < stroke("a10"));
        assert_eq!(
            stroke("x7"),
            [super::Run::Text("x".to_owned()), super::Run::Number(7)]
        );
    }

    #[test]
    fn variable_becomes_a_chain_of_mappings() {
        let (variables, problems) = select_in(&[
            ("Http_Sec__Nums__0", "7"),
            ("Http_Host", "~"),
            ("Http_Tags", "[]"),
            ("Http_Sec", "{}"),
            ("Http_Name", "null"),
            ("Http_Text", "Null"),
        ]);
        assert!(problems.is_empty(), "{problems}");
        assert_eq!(
            names(&variables),
            [
                "Http_Host",
                "Http_Name",
                "Http_Sec",
                "Http_Sec__Nums__0",
                "Http_Tags",
                "Http_Text"
            ]
        );
        let root = |name: &str| {
            let variable = variables
                .iter()
                .find(|variable| variable.name == name)
                .unwrap();
            let tree = tree(variable);
            let (key, value) = tree.entries().unwrap().first().unwrap();
            (key.text().to_owned(), value.clone())
        };
        assert_eq!(root("Http_Host").0, "Host");
        assert!(root("Http_Host").1.is_null());
        assert!(root("Http_Tags").1.is_empty());
        assert!(root("Http_Sec").1.is_empty());
        assert!(root("Http_Name").1.is_null());
        assert_eq!(root("Http_Text").1.text(), Some("Null"));
        let (key, nums) = root("Http_Sec__Nums__0");
        assert_eq!(key, "Sec");
        assert_eq!(nums.entries().unwrap().first().unwrap().0.text(), "Nums");
        assert!(matches!(nums.mark(), Mark::Env(name) if &**name == "Http_Sec__Nums__0"));
    }

    #[test]
    fn split_follows_double_underscores() {
        assert_eq!(split("Name").unwrap(), ["Name"]);
        assert_eq!(split("Sec__Nums__0").unwrap(), ["Sec", "Nums", "0"]);
        assert!(split("").is_err());
        assert!(split("Sec___Name").is_err());
    }
}
