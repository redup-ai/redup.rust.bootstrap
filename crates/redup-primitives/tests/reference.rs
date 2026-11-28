//! Сверка с таблицей ожидаемых результатов.
//!
//! Таблица — файл TSV. Строка задаёт одну проверку: вид значения, вход и ожидаемый результат.
//! Вход и поля результата экранированы: `\t`, `\n`, `\r`, `\\`.
//!
//! | Вид | Вход | Ожидаемый результат после `ok` |
//! |---|---|---|
//! | `u8` … `u64`, `i8` … `i64` | целое с суффиксом | число; запись с суффиксом |
//! | `t` | длительность | число наносекунд |
//! | `a` | адрес | хост; порт; схема (`null`, `True`, `False`); режим TLS; запись |
//! | `al` | список адресов через `;` | число адресов; записи через пробел, `\|`, пробел |
//! | `d` | момент времени | число секунд от `1970-01-01T00:00:00Z` |
//!
//! После `err` полей нет. Таблица поставляется отдельно от репозитория; путь к ней задаёт
//! переменная окружения `REDUP_PRIMITIVES_REFERENCE`. Без неё проверки не выполняются.
//!
//! Число без единицы не является длительностью, даже если таблица читает его иначе. Момент
//! времени проверяется в одну сторону: всё, что читается здесь, таблица должна читать тем же
//! моментом.

use redup_primitives::{
    Address, DurationError, Scheme, Timestamp, format_size, parse_duration, parse_size,
};

/// Переменная окружения с путём к таблице ожидаемых результатов.
const REFERENCE: &str = "REDUP_PRIMITIVES_REFERENCE";

/// Возвращает строку таблицы в исходном виде.
fn unescape(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            result.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => result.push('\t'),
            Some('n') => result.push('\n'),
            Some('r') => result.push('\r'),
            Some(other) => result.push(other),
            None => result.push('\\'),
        }
    }
    result
}

/// Сравнивает ожидаемые поля с фактическими и записывает расхождение.
fn expect_fields(
    mismatches: &mut Vec<String>,
    kind: &str,
    text: &str,
    actual: Vec<String>,
    expected: &[String],
) {
    if actual != expected {
        mismatches.push(format!(
            "{kind}\t{text:?}\tread as {actual:?}, expected {expected:?}"
        ));
    }
}

/// Проверяет целое число с суффиксом.
fn check_size<T>(
    text: &str,
    status: &str,
    rest: &[String],
    mismatches: &mut Vec<String>,
    kind: &str,
) where
    T: TryFrom<i128> + Into<i128> + Copy + std::fmt::Display,
{
    match (status, parse_size::<T>(text)) {
        ("ok", Ok(value)) => {
            let numeric: i128 = value.into();
            expect_fields(
                mismatches,
                kind,
                text,
                vec![numeric.to_string(), format_size(value)],
                rest,
            );
        }
        ("ok", Err(error)) => mismatches.push(format!("{kind}\t{text:?}\trejected: {error}")),
        (_, Ok(value)) => mismatches.push(format!("{kind}\t{text:?}\tread as {value}")),
        (_, Err(_)) => {}
    }
}

/// Проверяет длительность. Число без единицы таблица может читать как число дней; здесь это
/// ошибка, и она — единственное допускаемое расхождение.
fn check_duration(text: &str, status: &str, rest: &[String], mismatches: &mut Vec<String>) {
    match (status, parse_duration(text)) {
        ("ok", Err(DurationError::MissingUnit)) => {}
        ("ok", Ok(value)) => {
            expect_fields(
                mismatches,
                "t",
                text,
                vec![value.as_nanos().to_string()],
                rest,
            );
        }
        ("ok", Err(error)) => mismatches.push(format!("t\t{text:?}\trejected: {error}")),
        (_, Ok(value)) => mismatches.push(format!("t\t{text:?}\tread as {value:?}")),
        (_, Err(_)) => {}
    }
}

/// Логическое значение в терминах таблицы.
fn flag(value: bool) -> &'static str {
    if value { "True" } else { "False" }
}

/// Схема в терминах таблицы: записана ли она и что обозначает.
fn scheme_name(scheme: Scheme) -> &'static str {
    match scheme {
        Scheme::None => "null",
        Scheme::Https => "True",
        Scheme::Http => "False",
    }
}

/// Проверяет адрес.
fn check_address(text: &str, status: &str, rest: &[String], mismatches: &mut Vec<String>) {
    match (status, Address::parse(text)) {
        ("ok", Ok(address)) => expect_fields(
            mismatches,
            "a",
            text,
            vec![
                address.host().to_owned(),
                address.port().to_string(),
                scheme_name(address.scheme()).to_owned(),
                flag(address.is_tls()).to_owned(),
                address.to_string(),
            ],
            rest,
        ),
        ("ok", Err(error)) => mismatches.push(format!("a\t{text:?}\trejected: {error}")),
        (_, Ok(address)) => mismatches.push(format!("a\t{text:?}\tread as {address}")),
        (_, Err(_)) => {}
    }
}

/// Проверяет список адресов.
fn check_list(text: &str, status: &str, rest: &[String], mismatches: &mut Vec<String>) {
    match (status, Address::parse_list(text)) {
        ("ok", Ok(list)) => {
            let written: Vec<String> = list.iter().map(ToString::to_string).collect();
            expect_fields(
                mismatches,
                "al",
                text,
                vec![list.len().to_string(), written.join(" | ")],
                rest,
            );
        }
        ("ok", Err(error)) => mismatches.push(format!("al\t{text:?}\trejected: {error}")),
        (_, Ok(list)) => mismatches.push(format!("al\t{text:?}\tread as {list:?}")),
        (_, Err(_)) => {}
    }
}

/// Проверяет момент времени в одну сторону: прочитанное здесь таблица читает тем же моментом.
fn check_timestamp(text: &str, status: &str, rest: &[String], mismatches: &mut Vec<String>) {
    if let Ok(moment) = text.parse::<Timestamp>() {
        let same = status == "ok"
            && rest
                .first()
                .is_some_and(|seconds| seconds == &moment.as_unix_seconds().to_string());
        if !same {
            mismatches.push(format!("d\t{text:?}\tread as {moment}"));
        }
    }
}

#[test]
fn replay_reference_table_when_provided() {
    let Ok(path) = std::env::var(REFERENCE) else {
        eprintln!("{REFERENCE} is not set: the reference table is not checked");
        return;
    };
    let table = std::fs::read_to_string(&path).expect("the reference table must be readable");

    let mut checked = 0_usize;
    let mut mismatches = Vec::new();
    for line in table.lines() {
        let mut fields = line.split('\t');
        let kind = fields.next().expect("kind");
        let text = unescape(fields.next().expect("input"));
        let status = fields.next().expect("status");
        let rest: Vec<String> = fields.map(unescape).collect();
        checked += 1;
        match kind {
            "u8" => check_size::<u8>(&text, status, &rest, &mut mismatches, kind),
            "u16" => check_size::<u16>(&text, status, &rest, &mut mismatches, kind),
            "u32" => check_size::<u32>(&text, status, &rest, &mut mismatches, kind),
            "u64" => check_size::<u64>(&text, status, &rest, &mut mismatches, kind),
            "i8" => check_size::<i8>(&text, status, &rest, &mut mismatches, kind),
            "i16" => check_size::<i16>(&text, status, &rest, &mut mismatches, kind),
            "i32" => check_size::<i32>(&text, status, &rest, &mut mismatches, kind),
            "i64" => check_size::<i64>(&text, status, &rest, &mut mismatches, kind),
            "t" => check_duration(&text, status, &rest, &mut mismatches),
            "a" => check_address(&text, status, &rest, &mut mismatches),
            "al" => check_list(&text, status, &rest, &mut mismatches),
            "d" => check_timestamp(&text, status, &rest, &mut mismatches),
            other => mismatches.push(format!("unknown kind {other:?}")),
        }
    }

    assert!(checked > 0, "the reference table is empty");
    eprintln!("{checked} rows of the reference table checked");
    assert!(
        mismatches.is_empty(),
        "{} of {checked} rows differ:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}
