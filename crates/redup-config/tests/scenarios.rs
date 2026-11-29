//! Сценарии чтения конфигурации: источники и приоритет, `~`, `{}`, `[]`, строгость, переменные
//! окружения, проверка, секции-расширения, скаляры и флаги.

use std::collections::BTreeMap;
use std::fs;
use std::time::Duration;

use bitflags::bitflags;
use redup_config::{
    Checked, Config, Extensible, ExtensibleConfig, ExtraSection, Global, HexBytes, Loaded, Problem,
    Problems, Report, Source, flags, load,
};
use redup_primitives::{Hash128, Timestamp};
use time::{Date, Month, Time};
use uuid::Uuid;

/// Лабораторная модель источников и приоритета.
#[derive(Debug, Clone, PartialEq, Config)]
struct SourcesConfig {
    /// Порт прослушивания.
    port: i32,
    /// Имя хоста.
    host: String,
    /// Тэги.
    tags: Vec<String>,
}

impl Default for SourcesConfig {
    fn default() -> Self {
        Self {
            port: 4200,
            host: "localhost".to_owned(),
            tags: Vec::new(),
        }
    }
}

/// Лабораторная модель `~`, `{}`, `[]`.
#[derive(Debug, Clone, PartialEq, Config)]
struct NullsConfig {
    /// Скаляр.
    scalar: String,
    /// Число.
    number: i32,
    /// Необязательное число.
    nullable_number: Option<i32>,
    /// Секция.
    section: NullsSection,
    /// Необязательная секция.
    nullable_section: Option<NullsSection>,
    /// Последовательность.
    sequence: Vec<String>,
    /// Необязательная последовательность.
    nullable_sequence: Option<Vec<String>>,
    /// Словарь.
    map: BTreeMap<String, i32>,
    /// Необязательный словарь.
    nullable_map: Option<BTreeMap<String, i32>>,
}

impl Default for NullsConfig {
    fn default() -> Self {
        Self {
            scalar: "abc".to_owned(),
            number: 5,
            nullable_number: Some(7),
            section: NullsSection::default(),
            nullable_section: Some(NullsSection::default()),
            sequence: vec!["a".to_owned(), "b".to_owned()],
            nullable_sequence: Some(vec!["x".to_owned()]),
            map: BTreeMap::from([("a".to_owned(), 1)]),
            nullable_map: Some(BTreeMap::from([("k".to_owned(), 2)])),
        }
    }
}

/// Секция с двумя числами.
#[derive(Debug, Clone, Default, PartialEq, Config)]
struct NullsSection {
    /// Первое.
    value_1: i32,
    /// Второе.
    value_2: i32,
}

/// Лабораторная модель строгости к неизвестным именам.
#[derive(Debug, Clone, PartialEq, Config)]
struct StrictConfig {
    /// Порт.
    port: i32,
    /// Хост.
    host: String,
    /// Вложенная секция.
    nested: Option<StrictNested>,
}

impl Default for StrictConfig {
    fn default() -> Self {
        Self {
            port: 1,
            host: "localhost".to_owned(),
            nested: Some(StrictNested::default()),
        }
    }
}

/// Вложенная секция.
#[derive(Debug, Clone, Default, PartialEq, Config)]
struct StrictNested {
    /// Значение.
    value: i32,
}

/// Лабораторная модель грамматики окружения.
#[derive(Debug, Clone, PartialEq, Config)]
struct EnvGrammarConfig {
    /// Имя.
    name: Option<f32>,
    /// Порт.
    port: i32,
    /// Таймаут.
    timeout: Duration,
    /// Флаг.
    flag: Option<bool>,
    /// Вектор.
    vector: Vec<Option<String>>,
    /// Словарь.
    map: BTreeMap<String, String>,
    /// Секция.
    sec: EnvSection,
}

impl Default for EnvGrammarConfig {
    fn default() -> Self {
        Self {
            name: Some(0.33),
            port: 4200,
            timeout: Duration::from_secs(5 * 60),
            flag: Some(true),
            vector: vec![Some("a".to_owned()), None, Some("b".to_owned())],
            map: BTreeMap::from([("k1".to_owned(), "v1".to_owned())]),
            sec: EnvSection::default(),
        }
    }
}

/// Секция с числами.
#[derive(Debug, Clone, Default, PartialEq, Config)]
struct EnvSection {
    /// Внутреннее значение.
    inner: String,
    /// Числа.
    nums: Vec<i32>,
}

/// Лабораторная модель проверки.
#[derive(Debug, Clone, PartialEq, Config)]
#[config(validate)]
struct ValidConfig {
    /// Первая секция.
    first: Option<ValidSection>,
    /// Вторая секция.
    second: Option<ValidSection>,
    /// Строка.
    text: String,
}

impl Default for ValidConfig {
    fn default() -> Self {
        Self {
            first: None,
            second: None,
            text: "ok".to_owned(),
        }
    }
}

impl ValidConfig {
    fn validate(&self, report: &mut Report) {
        if self.text == "bad" {
            report.error("text", "Root string is bad.");
        }
        if let (Some(first), Some(second)) = (&self.first, &self.second)
            && first.tag != second.tag
        {
            report.warning("second", "Tags of the sections differ.");
        }
    }
}

/// Секция с признаками ошибок.
#[derive(Debug, Clone, Default, PartialEq, Config)]
#[config(validate)]
struct ValidSection {
    /// Ошибка.
    err: bool,
    /// Предупреждение.
    war: bool,
    /// Тег.
    tag: String,
}

impl ValidSection {
    fn validate(&self, report: &mut Report) {
        if self.err {
            report.error("err", "Error");
        }
        if self.war {
            report.warning("war", "Notice");
        }
    }
}

/// Режим доступа.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Config)]
enum Mode {
    /// Только чтение.
    ReadOnly,
    /// Чтение и запись.
    #[default]
    ReadWrite,
    /// Полный доступ.
    Full,
}

/// Конфигурация с режимом доступа.
#[derive(Debug, Clone, Default, PartialEq, Config)]
struct ModeConfig {
    /// Режим.
    mode: Mode,
}

/// Лабораторная модель обязательных полей.
#[derive(Debug, Clone, Default, PartialEq, Config)]
struct RequiredConfig {
    /// Имя хранилища.
    #[config(required)]
    name: Option<String>,
    /// Подключение. Отсутствует — модуль выключен.
    connection: Option<RequiredSection>,
    /// Имя корзины.
    #[config(required)]
    bucket: Option<String>,
}

/// Раздел с обязательным полем.
#[derive(Debug, Clone, Default, PartialEq, Config)]
struct RequiredSection {
    /// Адрес сервера.
    #[config(required)]
    address: Option<String>,
    /// Порт.
    port: i32,
}

/// Лабораторная модель обязательного поля вместе с собственной проверкой.
#[derive(Debug, Clone, Default, PartialEq, Config)]
#[config(validate)]
struct RequiredValidConfig {
    /// Число.
    #[config(required)]
    number: Option<i32>,
    /// Тэг.
    tag: String,
}

impl RequiredValidConfig {
    fn validate(&self, report: &mut Report) {
        if self.tag.is_empty() {
            report.error("tag", "The tag is empty.");
        }
    }
}

/// Хозяин секций-расширений с обязательным полем и собственной проверкой.
#[derive(Debug, Clone, Default, PartialEq, Config)]
#[config(validate)]
struct CheckedHostConfig {
    /// Порт.
    port: i32,
    /// Имя.
    #[config(required)]
    name: Option<String>,
}

impl CheckedHostConfig {
    fn validate(&self, report: &mut Report) {
        if self.port == 1 {
            report.error("port", "Port 1 does not need a database.");
        }
    }
}

/// Расширение с базой данных для хозяина с проверкой.
#[derive(Debug, Clone, Default, PartialEq, Config)]
struct CheckedSqlConfig {
    /// Строка подключения.
    connection: String,
    /// База.
    #[config(required)]
    database: Option<String>,
}

impl ExtraSection for CheckedSqlConfig {
    type Host = CheckedHostConfig;
}

bitflags! {
    /// Слои, которые строит индекс.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    struct Layers: u32 {
        /// Ничего.
        const None = 0;
        /// Карта групп.
        const GroupMap = 1;
        /// Метаданные документов.
        const DocMeta = 2;
    }
}

flags!(Layers);

/// Юлианский день даты `1970-01-01`.
const EPOCH_DAY: i32 = 2_440_588;

/// Лабораторная модель скаляров: идентификатор, отпечаток, байты, дата, время, момент и флаги.
#[derive(Debug, Clone, PartialEq, Config)]
struct ValuesConfig {
    /// Идентификатор.
    id: Uuid,
    /// Отпечаток.
    hash: Hash128,
    /// Заголовок.
    header: HexBytes,
    /// Дата.
    since: Date,
    /// Время.
    at: Time,
    /// Момент.
    moment: Timestamp,
    /// Слои.
    layers: Layers,
    /// Необязательная дата.
    until: Option<Date>,
    /// Праздники.
    holidays: Vec<Date>,
}

impl Default for ValuesConfig {
    fn default() -> Self {
        Self {
            id: Uuid::nil(),
            hash: Hash128::ZERO,
            header: HexBytes::from(vec![0x50, 0x4B, 0x03]),
            since: Date::from_julian_day(EPOCH_DAY).unwrap_or(Date::MIN),
            at: Time::MIDNIGHT,
            moment: Timestamp::UNIX_EPOCH,
            layers: Layers::empty(),
            until: None,
            holidays: Vec::new(),
        }
    }
}

/// Календарная дата; ошибка построения передаётся тесту.
fn date(year: i32, month: Month, day: u8) -> Result<Date, Box<dyn std::error::Error>> {
    Ok(Date::from_calendar_date(year, month, day)?)
}

/// Хозяин секций-расширений.
#[derive(Debug, Clone, Default, PartialEq, Config)]
struct DemoConfig {
    /// Порт.
    port: i32,
}

/// Расширение с базой данных.
#[derive(Debug, Clone, Default, PartialEq, Config)]
struct SqlConfig {
    /// Строка подключения.
    connection: String,
}

impl ExtraSection for SqlConfig {
    type Host = DemoConfig;
}

type Files<'a> = &'a [(&'a str, &'a str)];
type Variables<'a> = &'a [(&'a str, &'a str)];
type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Хозяин с расширением `SqlConfig`.
type DemoExtensible = Extensible<DemoConfig, (Option<SqlConfig>, ())>;

/// Результат чтения вместе с песочницей, из которой он получен. Проблемы печатаются путями
/// относительно песочницы.
struct Reading<T> {
    sandbox: tempfile::TempDir,
    result: Result<Loaded<T>, Problems>,
}

impl<T> Reading<T> {
    /// Значение принятой конфигурации; отклонённая печатается вся и роняет тест.
    fn value(&self) -> T
    where
        T: Clone,
    {
        let Err(problems) = &self.result else {
            if let Ok(loaded) = &self.result {
                return loaded.value.clone();
            }
            unreachable!("конфигурация принята")
        };
        let report = self.shown(problems.iter()).join("\n");
        assert!(self.result.is_ok(), "{report}");
        unreachable!("проверка выше обязательна проваливается")
    }

    /// Значение принятое и все её предупреждения.
    fn value_and_warnings(&self) -> (T, Vec<String>)
    where
        T: Clone,
    {
        let warnings = self.warnings();
        (self.value(), warnings)
    }

    /// Все проблемы отклонённой конфигурации — по строке на проблему.
    fn problems(&self) -> Vec<String> {
        match &self.result {
            Ok(_) => Vec::new(),
            Err(problems) => self.shown(problems.iter()),
        }
    }

    /// Предупреждения; у отклонённой конфигурации — все её проблемы.
    fn warnings(&self) -> Vec<String> {
        match &self.result {
            Ok(loaded) => self.shown(loaded.warnings.iter()),
            Err(problems) => self.shown(problems.iter()),
        }
    }

    fn shown<'a>(&self, problems: impl IntoIterator<Item = &'a Problem>) -> Vec<String> {
        let prefix = format!("{}/", self.sandbox.path().display());
        problems
            .into_iter()
            .map(|problem| problem.to_string().replace(&prefix, ""))
            .collect()
    }
}

/// Песочница с файлами `files`; без них — просто существующий каталог.
fn sandbox(files: Files<'_>) -> Result<tempfile::TempDir, Box<dyn std::error::Error>> {
    let sandbox = tempfile::tempdir()?;
    for (name, text) in files {
        let path = sandbox.path().join(name);
        fs::create_dir_all(path.parent().ok_or("no parent")?)?;
        fs::write(path, text)?;
    }
    Ok(sandbox)
}

/// Читает `T` из каталога с файлами, без переменных окружения.
fn read<T: Config>(files: Files<'_>) -> Result<Reading<T>, Box<dyn std::error::Error>> {
    read_with(files, &[], None)
}

/// Читает `T` по переменным окружения; каталога с файлами нет, поэтому нет и предупреждения
/// об отсутствии файла.
fn read_env<T: Config>(
    environment: Variables<'_>,
) -> Result<Reading<T>, Box<dyn std::error::Error>> {
    let sandbox = tempfile::tempdir()?;
    let directory = sandbox.path().join("missing");
    let source = Source::directory(directory).environment(environment.iter().copied());
    Ok(Reading {
        result: load::<T>(&source),
        sandbox,
    })
}

/// Читает `T` из каталога с файлами, с суффиксом окружения и переменными окружения.
fn read_with<T: Config>(
    files: Files<'_>,
    environment: Variables<'_>,
    suffix: Option<&str>,
) -> Result<Reading<T>, Box<dyn std::error::Error>> {
    let sandbox = sandbox(files)?;
    let source = Source::directory(sandbox.path());
    let source = match suffix {
        Some(suffix) => source.env_suffix(suffix),
        None => source,
    };
    let result = load::<T>(&source.environment(environment.iter().copied()));
    Ok(Reading { sandbox, result })
}

/// Читает хозяина с расширением `SqlConfig` из каталога с файлами.
fn read_extensible(
    files: Files<'_>,
) -> Result<Reading<DemoExtensible>, Box<dyn std::error::Error>> {
    let sandbox = sandbox(files)?;
    let result = DemoConfig::open(&Source::directory(sandbox.path()))
        .with::<SqlConfig>()
        .load();
    Ok(Reading { sandbox, result })
}

#[test]
fn without_files_the_defaults_are_used() -> TestResult {
    let missing = tempfile::tempdir().unwrap();
    let directory = missing.path().join("missing");
    let loaded = load::<SourcesConfig>(&Source::directory(directory)).unwrap();
    assert_eq!(loaded.value, SourcesConfig::default());
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);

    let reading = read::<SourcesConfig>(&[])?;
    assert_eq!(reading.value(), SourcesConfig::default());
    assert_eq!(
        reading.warnings(),
        ["no configuration file found: expected `Configs/Sources.yaml` or `config.yaml`"]
    );
    Ok(())
}

#[test]
fn special_file_is_read_as_a_whole_config() -> TestResult {
    let reading = read::<SourcesConfig>(&[(
        "Configs/Sources.yaml",
        "Port: 5003\nHost: Upper\ntags: [a, b]\n",
    )])?;
    assert!(reading.warnings().is_empty(), "{:?}", reading.warnings());
    let config = reading.value();
    assert_eq!((config.port, config.host.as_str()), (5003, "Upper"));
    assert_eq!(config.tags, ["a", "b"]);
    Ok(())
}

#[test]
fn global_file_is_read_by_section_name() -> TestResult {
    let reading = read::<SourcesConfig>(&[("config.yaml", "other: 1\nsources:\n  port: 5001\n")])?;
    assert!(reading.warnings().is_empty(), "{:?}", reading.warnings());
    assert_eq!(reading.value().port, 5001);

    let reading = read::<SourcesConfig>(&[("config.yaml", "other:\n  x: 1\n")])?;
    assert_eq!(reading.value().port, 4200);
    assert_eq!(
        reading.warnings(),
        ["config.yaml:1: the file has no section `sources`"]
    );

    let reading = read::<SourcesConfig>(&[("config.yaml", "Sources:\n  port: 5002\n")])?;
    assert_eq!(reading.value().port, 4200);
    assert_eq!(
        reading.warnings(),
        ["config.yaml:1: the file has no section `sources`"]
    );
    Ok(())
}

#[test]
fn both_files_at_once_is_an_error() -> TestResult {
    let reading = read::<SourcesConfig>(&[
        ("config.yaml", "sources:\n  port: 1\n"),
        ("Configs/Sources.yaml", "port: 2\n"),
    ])?;
    assert_eq!(
        reading.problems(),
        ["both `Configs/Sources.yaml` and `config.yaml` exist; keep one of them"]
    );
    Ok(())
}

#[test]
fn environment_suffix_overlays_the_file_and_environment_overlays_both() -> TestResult {
    let files = [
        ("Configs/Sources.yaml", "port: 1\n"),
        ("Configs/Sources.health.yaml", "port: 2\n"),
    ];
    assert_eq!(
        read_with::<SourcesConfig>(&files, &[], None)?.value().port,
        1
    );
    assert_eq!(
        read_with::<SourcesConfig>(&files, &[], Some("health"))?
            .value()
            .port,
        2
    );

    let reading = read_with::<SourcesConfig>(
        &files,
        &[("Sources_Host", "envhost"), ("Sources_Port", "7")],
        Some("health"),
    )?;
    let config = reading.value();
    assert_eq!((config.port, config.host.as_str()), (7, "envhost"));
    Ok(())
}

#[test]
fn environment_file_replaces_the_base_file_only_with_the_suffix() -> TestResult {
    let files = [
        ("Configs/Sources.yaml", "port: 1\nhost: base\n"),
        ("Configs/Sources.health.yaml", "port: 2\n"),
    ];
    let config = read_with::<SourcesConfig>(&files, &[], Some("health"))?.value();
    assert_eq!((config.port, config.host.as_str()), (2, "base"));
    Ok(())
}

#[test]
fn empty_or_comment_only_file_is_an_error() -> TestResult {
    for text in ["", "# only a comment\n"] {
        let reading = read::<SourcesConfig>(&[("Configs/Sources.yaml", text)])?;
        assert_eq!(
            reading.problems(),
            ["Configs/Sources.yaml:1: the file has no document"],
            "{text:?}"
        );
    }
    Ok(())
}

#[test]
fn invalid_yaml_is_reported_with_its_line() -> TestResult {
    let reading = read::<SourcesConfig>(&[("Configs/Sources.yaml", "port: [1, 2\n")])?;
    let problems = reading.problems();
    assert_eq!(problems.len(), 1);
    assert!(
        problems[0]
            .starts_with("Configs/Sources.yaml:2: invalid YAML: while parsing a flow sequence"),
        "{problems:?}"
    );

    let reading = read::<SourcesConfig>(&[("Configs/Sources.yaml", "port: 1\nport: 2\n")])?;
    assert_eq!(
        reading.problems(),
        ["Configs/Sources.yaml:2: duplicate name \"port\""]
    );
    Ok(())
}

#[test]
fn unknown_names_are_all_listed_with_similar_ones() -> TestResult {
    let reading = read::<StrictConfig>(&[(
        "Configs/Strict.yaml",
        "prot: 5\nhast: x\nzzz: 1\nnested:\n  valeu: 2\n",
    )])?;
    assert_eq!(
        reading.problems(),
        [
            "Configs/Strict.yaml:1: unknown name \"prot\" (similar: \"port\")",
            "Configs/Strict.yaml:2: unknown name \"hast\" (similar: \"host\")",
            "Configs/Strict.yaml:3: unknown name \"zzz\"",
            "Configs/Strict.yaml:5: nested: unknown name \"valeu\" (similar: \"value\")",
        ]
    );

    let reading = read::<StrictConfig>(&[("Configs/Strict.yaml", "PoRt: 80\n")])?;
    assert_eq!(
        reading.problems(),
        ["Configs/Strict.yaml:1: unknown name \"PoRt\" (similar: \"port\")"]
    );

    assert_eq!(
        read::<StrictConfig>(&[("Configs/Strict.yaml", "Port: 80\n")])?
            .value()
            .port,
        80
    );
    Ok(())
}

#[test]
fn lenient_variable_turns_unknown_names_into_warnings() -> TestResult {
    let reading = read_with::<StrictConfig>(
        &[("Configs/Strict.yaml", "prot: 5\nport: 42\n")],
        &[("REDUP_CONFIG_UNKNOWN_NAMES", "warn")],
        None,
    )?;
    let (config, warnings) = reading.value_and_warnings();
    assert_eq!(config.port, 42);
    assert_eq!(
        warnings,
        [
            "Configs/Strict.yaml:1: unknown name \"prot\" (similar: \"port\")",
            "unknown names are warnings because REDUP_CONFIG_UNKNOWN_NAMES=warn is set; fix the names above and remove the variable",
        ]
    );
    Ok(())
}

#[test]
fn tilde_nullifies_optional_nodes_and_rejects_the_rest() -> TestResult {
    let reading = read::<NullsConfig>(&[(
        "Configs/Nulls.yaml",
        "nullableNumber: ~\nnullableSection: null\nnullableSequence: NULL\nnullableMap: ~\n",
    )])?;
    let expected = NullsConfig {
        nullable_number: None,
        nullable_section: None,
        nullable_sequence: None,
        nullable_map: None,
        ..NullsConfig::default()
    };
    assert_eq!(reading.value(), expected);

    for (yaml, path, shape) in [
        ("scalar: ~\n", "scalar", "a string"),
        ("number: null\n", "number", "an integer"),
        ("section: ~\n", "section", "a section"),
        ("sequence: ~\n", "sequence", "a sequence"),
        ("map: ~\n", "map", "a mapping"),
        ("section: 5\n", "section", "a section"),
    ] {
        let reading = read::<NullsConfig>(&[("Configs/Nulls.yaml", yaml)])?;
        let got = if yaml == "section: 5\n" {
            "a scalar"
        } else {
            "null"
        };
        assert_eq!(
            reading.problems(),
            [format!(
                "Configs/Nulls.yaml:1: {path}: expected {shape}, got {got}"
            )],
            "{yaml:?}"
        );
    }
    Ok(())
}

#[test]
fn empty_brackets_clear_collections_and_empty_section_changes_nothing() -> TestResult {
    let reading = read::<NullsConfig>(&[(
        "Configs/Nulls.yaml",
        "map: {}\nsequence: []\nsection: {}\nnullableSection: {}\n",
    )])?;
    let expected = NullsConfig {
        map: BTreeMap::new(),
        sequence: Vec::new(),
        ..NullsConfig::default()
    };
    assert_eq!(reading.value(), expected);
    Ok(())
}

#[test]
fn environment_addresses_nodes_by_double_underscore() -> TestResult {
    let reading = read_env::<EnvGrammarConfig>(&[
        ("EnvGrammar_Port", "4300"),
        ("envGrammar_Name", "0.7"),
        ("envgrammar_Host", "ignored"),
        ("ENVGRAMMAR_Flag", "false"),
        ("EnvGrammar_Flag", "~"),
        ("EnvGrammar_Vector__2", "c"),
        ("EnvGrammar_Map__dot.ted", "y"),
        ("EnvGrammar_Sec__Nums__0", "7"),
        ("EnvGrammar_Sec__Nums__1", "9"),
        ("EnvGrammar_Timeout", "1s"),
    ])?;
    let (config, warnings) = reading.value_and_warnings();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(config.port, 4300);
    assert_eq!(config.name, Some(0.7));
    assert_eq!(config.flag, None);
    assert_eq!(config.timeout, Duration::from_secs(1));
    assert_eq!(
        config.vector,
        [Some("a".to_owned()), None, Some("c".to_owned())]
    );
    assert_eq!(
        config.map,
        BTreeMap::from([
            ("k1".to_owned(), "v1".to_owned()),
            ("dot.ted".to_owned(), "y".to_owned())
        ])
    );
    assert_eq!(config.sec.nums, [7, 9]);
    Ok(())
}

#[test]
fn environment_numbers_elements_from_zero_without_gaps() -> TestResult {
    // Числа в индексах сравниваются как числа: `__10` накладывается после `__2`, хотя строкой оно меньше.
    let letters = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k"];
    let names: Vec<String> = (0..letters.len())
        .map(|index| format!("EnvGrammar_Vector__{index}"))
        .collect();
    let mut variables = vec![("EnvGrammar_Vector", "[]")];
    for (name, letter) in names.iter().zip(letters) {
        variables.push((name.as_str(), letter));
    }
    let reading = read_env::<EnvGrammarConfig>(&variables)?;
    let texts: Vec<String> = reading
        .value()
        .vector
        .into_iter()
        .map(|item| item.unwrap_or_default())
        .collect();
    assert_eq!(texts, letters);

    let reading = read_env::<EnvGrammarConfig>(&[
        ("EnvGrammar_Vector", "[]"),
        ("EnvGrammar_Vector__2", "c"),
    ])?;
    assert_eq!(
        reading.problems(),
        [
            "environment variable EnvGrammar_Vector__2: vector[2]: the element is out of turn: elements are numbered from 0 without gaps"
        ]
    );
    Ok(())
}

#[test]
fn broken_environment_names_are_errors() -> TestResult {
    let reading = read_env::<EnvGrammarConfig>(&[("EnvGrammar__Port", "1")])?;
    assert_eq!(
        reading.problems(),
        [
            "environment variable EnvGrammar__Port: a field name is expected right after the name of the configuration; levels are separated by `__`"
        ]
    );

    let reading = read_env::<EnvGrammarConfig>(&[("EnvGrammar_Port_x", "1")])?;
    assert_eq!(
        reading.problems(),
        [
            "environment variable EnvGrammar_Port_x: a single underscore inside \"Port_x\" is not allowed: levels are separated by `__`"
        ]
    );
    Ok(())
}

#[test]
fn environment_value_of_wrong_shape_or_index_is_an_error() -> TestResult {
    let cases = [
        (
            ("EnvGrammar_Sec", "abc"),
            "environment variable EnvGrammar_Sec: sec: expected a section, got a scalar",
        ),
        (
            ("EnvGrammar_Vector", "abc"),
            "environment variable EnvGrammar_Vector: vector: expected a sequence, got a scalar",
        ),
        (
            ("EnvGrammar_Vector__A", "x"),
            "environment variable EnvGrammar_Vector__A: vector: expected an index of an element, got \"A\"",
        ),
        (
            ("EnvGrammar_Vector__5", "x"),
            "environment variable EnvGrammar_Vector__5: vector[5]: the element is out of turn: elements are numbered from 0 without gaps",
        ),
        (
            ("EnvGrammar_Port", "abc"),
            "environment variable EnvGrammar_Port: port: \"abc\" is not an integer: unknown size suffix 'abc'",
        ),
    ];
    for (variable, expected) in cases {
        let reading = read_env::<EnvGrammarConfig>(&[variable])?;
        assert_eq!(reading.problems(), [expected], "{variable:?}");
    }
    Ok(())
}

#[test]
fn unknown_environment_names_follow_the_strictness() -> TestResult {
    let reading =
        read_env::<EnvGrammarConfig>(&[("EnvGrammar_Prot", "5"), ("EnvGrammar_Sec__Inenr", "1")])?;
    assert_eq!(
        reading.problems(),
        [
            "environment variable EnvGrammar_Prot: unknown name \"Prot\" (similar: \"port\")",
            "environment variable EnvGrammar_Sec__Inenr: sec: unknown name \"Inenr\" (similar: \"inner\")",
        ]
    );
    Ok(())
}

#[test]
fn validation_collects_errors_and_warnings() -> TestResult {
    let reading =
        read::<ValidConfig>(&[("Configs/Valid.yaml", "first:\n  err: true\n  war: true\n")])?;
    assert_eq!(
        reading.problems(),
        ["first.err: Error", "first.war: Notice"]
    );

    let reading =
        read::<ValidConfig>(&[("Configs/Valid.yaml", "first:\n  war: true\ntext: bad\n")])?;
    assert_eq!(
        reading.problems(),
        ["first.war: Notice", "text: Root string is bad."]
    );

    let reading = read::<ValidConfig>(&[("Configs/Valid.yaml", "first:\n  war: true\n")])?;
    let (config, warnings) = reading.value_and_warnings();
    assert_eq!(warnings, ["first.war: Notice"]);
    assert!(config.first.unwrap().war);

    let reading = read::<ValidConfig>(&[(
        "Configs/Valid.yaml",
        "first:\n  tag: a\nsecond:\n  tag: b\n",
    )])?;
    let (_, warnings) = reading.value_and_warnings();
    assert_eq!(warnings, ["second: Tags of the sections differ."]);
    Ok(())
}

#[test]
fn enum_is_written_in_camel_case_and_read_ignores_case_and_separators() -> TestResult {
    for text in ["read-only", "READ_ONLY", "ReadOnly", "readOnly"] {
        let reading = read::<ModeConfig>(&[("Configs/Mode.yaml", &format!("mode: {text}\n"))])?;
        assert_eq!(reading.value().mode, Mode::ReadOnly, "{text}");
    }

    let reading = read::<ModeConfig>(&[("Configs/Mode.yaml", "mode: write\n")])?;
    assert_eq!(
        reading.problems(),
        [concat!(
            "Configs/Mode.yaml:1: mode: \"write\" is not a value of the enumeration: ",
            "unknown value; possible values: readOnly, readWrite, full"
        )]
    );
    Ok(())
}

#[test]
fn extra_sections_are_read_from_the_same_sources_as_the_host() -> TestResult {
    let reading = read_extensible(&[("Configs/Demo.yaml", "port: 1\nsql:\n  connection: a\n")])?;
    let (config, warnings) = reading.value_and_warnings();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(config.host.port, 1);
    assert_eq!(config.extras.0.as_ref().unwrap().connection, "a");

    let reading = read_extensible(&[(
        "config.yaml",
        "demo:\n  port: 2\n  sql:\n    connection: b\n",
    )])?;
    assert_eq!(reading.value().extras.0.as_ref().unwrap().connection, "b");

    let sandbox = sandbox(&[])?;
    let source = Source::directory(sandbox.path())
        .environment([("Demo_Sql__Connection", "c"), ("Demo_Port", "3")]);
    let loaded = DemoConfig::open(&source)
        .with::<SqlConfig>()
        .load()
        .unwrap();
    assert_eq!(loaded.value.host.port, 3);
    assert_eq!(loaded.value.extras.0.as_ref().unwrap().connection, "c");
    Ok(())
}

#[test]
fn unknown_extra_section_or_field_is_an_unknown_name() -> TestResult {
    let reading = read_extensible(&[(
        "Configs/Demo.yaml",
        "port: 1\nsql:\n  connectin: a\ncache: {}\n",
    )])?;
    assert_eq!(
        reading.problems(),
        [
            "Configs/Demo.yaml:3: sql: unknown name \"connectin\" (similar: \"connection\")",
            "Configs/Demo.yaml:4: unknown name \"cache\"",
        ]
    );
    Ok(())
}

#[test]
fn cross_section_check_sees_the_host_and_the_extensions() -> TestResult {
    let sandbox = sandbox(&[("Configs/Demo.yaml", "port: 1\nsql:\n  connection: a\n")])?;
    let source = Source::directory(sandbox.path());
    let checked: Checked<DemoConfig, (Option<SqlConfig>, ())> =
        DemoConfig::open(&source).with::<SqlConfig>().checking(
            |whole: &Extensible<DemoConfig, (Option<SqlConfig>, ())>, report| {
                if whole.host.port == 1
                    && whole
                        .extras
                        .0
                        .as_ref()
                        .is_some_and(|sql| !sql.connection.is_empty())
                {
                    report.error("sql", "Port 1 does not need a database.");
                }
            },
        );
    let result = checked.load();
    let reading = Reading { sandbox, result };
    assert_eq!(
        reading.problems(),
        ["sql: Port 1 does not need a database."]
    );
    Ok(())
}

#[test]
fn empty_dictionary_key_is_an_error() -> TestResult {
    let reading = read::<NullsConfig>(&[("Configs/Nulls.yaml", "map:\n  \"\": 1\n")])?;
    assert_eq!(
        reading.problems(),
        ["Configs/Nulls.yaml:2: map[\"\"]: a dictionary key must not be empty"]
    );
    let reading = read_env::<NullsConfig>(&[("Nulls_Map__", "1")])?;
    assert_eq!(
        reading.problems(),
        ["environment variable Nulls_Map__: a field name is expected between `__`"]
    );
    Ok(())
}

#[test]
fn empty_braces_of_absent_optional_section_give_the_defaults() -> TestResult {
    // У `ValidConfig` обе секции по умолчанию отсутствуют: `{}` строит раздел с умолчаниями.
    let reading = read::<ValidConfig>(&[("Configs/Valid.yaml", "first: {}\n")])?;
    let config = reading.value();
    assert_eq!(config.first, Some(ValidSection::default()));
    assert_eq!(config.second, None);
    assert_eq!(
        reading.warnings(),
        Vec::<String>::new(),
        "{:?}",
        reading.problems()
    );
    Ok(())
}

#[test]
fn yaml_replaces_the_dictionary_and_the_environment_merges_into_it() -> TestResult {
    // Словарь из yaml замещает умолчание целиком.
    let reading = read::<NullsConfig>(&[("Configs/Nulls.yaml", "map:\n  other: 2\n")])?;
    assert_eq!(
        reading.value().map,
        BTreeMap::from([("other".to_owned(), 2)])
    );

    // Словарь из окружения дополняет умолчание по ключам.
    let reading = read_env::<NullsConfig>(&[("Nulls_Map__5", "50")])?;
    assert_eq!(
        reading.value().map,
        BTreeMap::from([("a".to_owned(), 1), ("5".to_owned(), 50)])
    );

    // Вместе: файл замещает, окружение дополняет поверх него.
    let reading = read_with::<NullsConfig>(
        &[("Configs/Nulls.yaml", "map:\n  other: 2\n")],
        &[("Nulls_Map__5", "50")],
        None,
    )?;
    assert_eq!(
        reading.value().map,
        BTreeMap::from([("other".to_owned(), 2), ("5".to_owned(), 50)])
    );
    Ok(())
}

#[test]
fn extension_is_absent_until_its_section_is_found() -> TestResult {
    // Секции нет ни в одном источнике — расширение выключено.
    let reading = read_extensible(&[("Configs/Demo.yaml", "port: 1\n")])?;
    assert_eq!(reading.value().extras.0, None);

    // `~` в источнике — расширение тоже выключено.
    let reading = read_extensible(&[("Configs/Demo.yaml", "port: 1\nsql: ~\n")])?;
    assert_eq!(reading.value().extras.0, None);

    // Секция с полями — расширение с прочитанными значениями.
    let reading = read_extensible(&[("Configs/Demo.yaml", "port: 1\nsql:\n  connection: a\n")])?;
    assert_eq!(
        reading.value().extras.0,
        Some(SqlConfig {
            connection: "a".to_owned(),
        })
    );

    // `{}` у отсутствующего расширения — расширение с умолчаниями.
    let reading = read_extensible(&[("Configs/Demo.yaml", "port: 1\nsql: {}\n")])?;
    assert_eq!(reading.value().extras.0, Some(SqlConfig::default()));
    Ok(())
}

#[test]
fn global_check_rejects_unknown_top_level_names() -> TestResult {
    let sandbox = sandbox(&[(
        "config.yaml",
        "sources:\n  port: 1\nstric:\n  x: 1\noldStuff: 5\n",
    )])?;
    let problems = Global::new()
        .with::<SourcesConfig>()
        .check(&Source::directory(sandbox.path()))
        .err()
        .ok_or("expected the check to reject the file")?;
    let prefix = format!("{}/", sandbox.path().display());
    let shown: Vec<String> = problems
        .iter()
        .map(|problem| problem.to_string().replace(&prefix, ""))
        .collect();
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert_eq!(shown[0], "config.yaml:3: unknown name \"stric\"");
    assert_eq!(shown[1], "config.yaml:5: unknown name \"oldStuff\"");
    Ok(())
}

#[test]
fn global_check_warns_about_unknown_names_with_the_lenient_variable() -> TestResult {
    let sandbox = sandbox(&[("config.yaml", "sources:\n  port: 1\nstric:\n  x: 1\n")])?;
    let source =
        Source::directory(sandbox.path()).environment([("REDUP_CONFIG_UNKNOWN_NAMES", "warn")]);
    let warnings = Global::new()
        .with::<SourcesConfig>()
        .check(&source)
        .map_err(|problems| {
            problems
                .iter()
                .map(|problem| problem.to_string())
                .collect::<Vec<_>>()
                .join("; ")
        })?;
    let prefix = format!("{}/", sandbox.path().display());
    let shown: Vec<String> = warnings
        .iter()
        .map(|problem| problem.to_string().replace(&prefix, ""))
        .collect();
    assert_eq!(
        shown,
        [
            "config.yaml:3: unknown name \"stric\"",
            "unknown names are warnings because REDUP_CONFIG_UNKNOWN_NAMES=warn is set; \
             fix the names above and remove the variable",
        ]
    );
    Ok(())
}

#[test]
fn scalars_are_read_from_the_file_and_the_environment() -> TestResult {
    let reading = read::<ValuesConfig>(&[(
        "Configs/Values.yaml",
        concat!(
            "id: 01234567-89AB-CDEF-0123-456789ABCDEF\n",
            "hash: 000000000000000000000000DEADBEEF\n",
            "header: 504b03\n",
            "since: 2024-01-02\n",
            "at: 03:04\n",
            "moment: 2024-01-02T06:04:05+03:00\n",
            "layers: groupMap, docMeta\n",
            "until: 2024.12.31\n",
            "holidays: ['2024.01.01', 2024-05-01]\n",
        ),
    )])?;
    assert!(reading.warnings().is_empty(), "{:?}", reading.warnings());
    let value = reading.value();
    assert_eq!(
        value.id,
        Uuid::parse_str("01234567-89ab-cdef-0123-456789abcdef")?
    );
    assert_eq!(value.hash, Hash128::from(0xDEADBEEF_u128));
    assert_eq!(value.header.as_bytes(), [0x50, 0x4B, 0x03]);
    assert_eq!(value.since, date(2024, Month::January, 2)?);
    assert_eq!(value.at, Time::from_hms(3, 4, 0)?);
    assert_eq!(value.moment.to_string(), "2024-01-02 03:04:05Z");
    assert_eq!(value.layers, Layers::GroupMap | Layers::DocMeta);
    assert_eq!(value.until, Some(date(2024, Month::December, 31)?));
    assert_eq!(
        value.holidays,
        [date(2024, Month::January, 1)?, date(2024, Month::May, 1)?]
    );

    // Окружение накладывается поверх умолчаний: флаги, байты с префиксом, элемент списка и `~`.
    let reading = read_env::<ValuesConfig>(&[
        ("Values_Layers", "docmeta"),
        ("Values_Header", "0xDEADBEEF"),
        ("Values_Holidays__0", "2024-02-29"),
        ("Values_Until", "~"),
        ("Values_Moment", "2024-01-02 06:04:05Z"),
    ])?;
    let value = reading.value();
    assert_eq!(value.layers, Layers::DocMeta);
    assert_eq!(value.header.to_string(), "DEADBEEF");
    assert_eq!(value.holidays, [date(2024, Month::February, 29)?]);
    assert_eq!(value.until, None);
    assert_eq!(value.moment.to_string(), "2024-01-02 06:04:05Z");
    assert_eq!(value.since.to_string(), "1970-01-01");

    // Умолчания без источников.
    let reading = read::<ValuesConfig>(&[])?;
    assert_eq!(reading.value(), ValuesConfig::default());
    Ok(())
}

#[test]
fn flags_are_read_by_names_in_any_case_and_written_back() -> TestResult {
    for text in [
        "groupMap,docMeta",
        "GROUPMAP, DOCMETA",
        "group-map, doc_meta",
        "docMeta,docMeta,groupMap",
    ] {
        let reading =
            read::<ValuesConfig>(&[("Configs/Values.yaml", &format!("layers: {text}\n"))])?;
        assert_eq!(
            reading.value().layers,
            Layers::GroupMap | Layers::DocMeta,
            "{text}"
        );
    }
    let reading = read::<ValuesConfig>(&[("Configs/Values.yaml", "layers: none\n")])?;
    assert_eq!(reading.value().layers, Layers::empty());
    Ok(())
}

#[test]
fn invalid_scalars_and_flags_are_all_reported_with_their_paths() -> TestResult {
    let reading = read::<ValuesConfig>(&[(
        "Configs/Values.yaml",
        concat!(
            "id: zzz\n",
            "hash: xyz\n",
            "header: ABC\n",
            "since: 2024-13-77\n",
            "at: 99:99\n",
            "moment: notadate\n",
            "layers: purple\n",
            "until: 24.01.02\n",
            "holidays: ['2024-02-30']\n",
        ),
    )])?;
    let problems = reading.problems();
    assert_eq!(problems.len(), 9, "{problems:#?}");
    assert_eq!(
        problems[0],
        "Configs/Values.yaml:1: id: \"zzz\" is not a UUID: invalid character: found `z` at 0"
    );
    assert_eq!(
        problems[1],
        "Configs/Values.yaml:2: hash: \"xyz\" is not a hash: expected 32 hexadecimal digits"
    );
    assert_eq!(
        problems[2],
        concat!(
            "Configs/Values.yaml:3: header: \"ABC\" is not a byte array in hex: ",
            "an even number of hexadecimal digits is expected"
        )
    );
    assert_eq!(
        problems[3],
        concat!(
            "Configs/Values.yaml:4: since: \"2024-13-77\" is not a date: ",
            "a date in the form `YYYY-MM-DD` is expected"
        )
    );
    assert_eq!(
        problems[4],
        concat!(
            "Configs/Values.yaml:5: at: \"99:99\" is not a time: ",
            "a time in the form `HH:MM:SS` is expected"
        )
    );
    assert!(
        problems[5].starts_with("Configs/Values.yaml:6: moment: \"notadate\" is not a date-time"),
        "{}",
        problems[5]
    );
    assert_eq!(
        problems[6],
        concat!(
            "Configs/Values.yaml:7: layers: \"purple\" is not a set of flags: unknown value; ",
            "possible values: none, groupMap, docMeta"
        )
    );
    assert!(
        problems[7].starts_with("Configs/Values.yaml:8: until: \"24.01.02\" is not a date"),
        "{}",
        problems[7]
    );
    assert!(
        problems[8].starts_with("Configs/Values.yaml:9: holidays[0]: \"2024-02-30\" is not a date"),
        "{}",
        problems[8]
    );
    Ok(())
}

#[test]
fn required_fields_without_values_are_reported_with_their_descriptions() -> TestResult {
    // Ни одно обязательное поле не задано: обе ошибки сразу, с описанием поля.
    let reading = read_env::<RequiredConfig>(&[])?;
    assert_eq!(
        reading.problems(),
        [
            "name: the field is required, but the value is not set — Имя хранилища.",
            "bucket: the field is required, but the value is not set — Имя корзины.",
        ]
    );

    // Явный `~` — то же, что отсутствие значения.
    let reading = read::<RequiredConfig>(&[("Configs/Required.yaml", "name: ~\nbucket: b\n")])?;
    assert_eq!(
        reading.problems(),
        ["name: the field is required, but the value is not set — Имя хранилища."]
    );

    // Значение из файла или из окружения снимает ошибку; необязательная секция осталась выключенной.
    let reading = read_with::<RequiredConfig>(
        &[("Configs/Required.yaml", "name: a\n")],
        &[("Required_Bucket", "b")],
        None,
    )?;
    let value = reading.value();
    assert_eq!(
        (
            value.name.as_deref(),
            value.bucket.as_deref(),
            value.connection
        ),
        (Some("a"), Some("b"), None)
    );

    // Обязательное поле секции проверяется, только когда секция задана.
    let reading = read::<RequiredConfig>(&[(
        "Configs/Required.yaml",
        "name: a\nbucket: b\nconnection:\n  port: 5\n",
    )])?;
    assert_eq!(
        reading.problems(),
        ["connection.address: the field is required, but the value is not set — Адрес сервера."]
    );

    let reading = read::<RequiredConfig>(&[(
        "Configs/Required.yaml",
        "name: a\nbucket: b\nconnection:\n  address: h\n",
    )])?;
    assert_eq!(
        reading.value().connection,
        Some(RequiredSection {
            address: Some("h".to_owned()),
            port: 0,
        })
    );
    Ok(())
}

#[test]
fn required_fields_are_reported_before_the_own_check() -> TestResult {
    // Обязательное поле и собственная проверка: обе ошибки за один проход, поле — первым.
    let reading = read_env::<RequiredValidConfig>(&[])?;
    assert_eq!(
        reading.problems(),
        [
            "number: the field is required, but the value is not set — Число.",
            "tag: The tag is empty.",
        ]
    );
    let reading =
        read::<RequiredValidConfig>(&[("Configs/RequiredValid.yaml", "number: 1\ntag: t\n")])?;
    assert_eq!(
        reading.value(),
        RequiredValidConfig {
            number: Some(1),
            tag: "t".to_owned(),
        }
    );
    Ok(())
}

#[test]
fn host_and_extensions_keep_their_own_checks() -> TestResult {
    let first = sandbox(&[(
        "Configs/CheckedHost.yaml",
        "port: 1\ncheckedSql:\n  connection: a\n",
    )])?;
    let source = Source::directory(first.path());
    let problems = CheckedHostConfig::open(&source)
        .with::<CheckedSqlConfig>()
        .load()
        .err()
        .ok_or("the configuration is accepted")?;
    let shown: Vec<String> = problems.iter().map(ToString::to_string).collect();
    assert_eq!(
        shown,
        [
            "name: the field is required, but the value is not set — Имя.",
            "port: Port 1 does not need a database.",
            "checkedSql.database: the field is required, but the value is not set — База.",
        ]
    );

    // Всё задано: хозяин читается с расширением.
    let second = sandbox(&[(
        "Configs/CheckedHost.yaml",
        "port: 2\nname: n\ncheckedSql:\n  connection: a\n  database: d\n",
    )])?;
    let source = Source::directory(second.path());
    let loaded = CheckedHostConfig::open(&source)
        .with::<CheckedSqlConfig>()
        .load()
        .map_err(|problems| problems.to_string())?;
    assert_eq!(
        loaded.value.host,
        CheckedHostConfig {
            port: 2,
            name: Some("n".to_owned())
        }
    );
    assert_eq!(
        loaded.value.extras.0,
        Some(CheckedSqlConfig {
            connection: "a".to_owned(),
            database: Some("d".to_owned()),
        })
    );
    Ok(())
}
