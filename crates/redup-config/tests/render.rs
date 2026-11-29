//! Снимки выгрузки: умолчания, образец, текущие значения, общий файл из двух конфигураций,
//! перенос комментариев, экранирование строк, последовательности, словари, перечисления
//! и флаги с дополнением комментария, скаляры и статус с маскированием секретов.
//!
//! Каждый снимок лежит в `tests/snapshots/` и просматривается глазами.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

use bitflags::bitflags;
use redup_config::{
    Config, Extensible, ExtraSection, Global, HexBytes, Node, Source, flags, load, render,
    render_default, render_sample, status,
};
use redup_primitives::{Hash128, Timestamp};
use time::{Date, Time};
use uuid::Uuid;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Сверяет текст со снимком из каталога снимков. С переменной `SNAPSHOT_WRITE` снимок не сверяется,
/// а записывается заново — после сознательного изменения правил выгрузки; записанное читается глазами.
fn snapshot(name: &str, text: &str) -> Result<(), Box<dyn std::error::Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/snapshots")
        .join(format!("{name}.txt"));
    if std::env::var_os("SNAPSHOT_WRITE").is_some() {
        return fs::write(&path, text).map_err(|error| format!("snapshot {name}: {error}").into());
    }
    let expected =
        fs::read_to_string(&path).map_err(|error| format!("snapshot {name}: {error}"))?;
    assert_eq!(text, expected, "snapshot {name} diverged");
    Ok(())
}

/// Режим доставки.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Config)]
enum Delivery {
    /// Курьером.
    #[default]
    Courier,
    /// Самовывоз.
    Pickup,
    /// Почтой.
    Post,
}

/// Секция хранилища вложений.
#[derive(Debug, Clone, Default, PartialEq, Config)]
struct StorageSection {
    /// Директория файлов.
    directory: String,
    /// Лимит размера в байтах.
    limit: u64,
}

/// Секция получателя.
#[derive(Debug, Clone, Default, PartialEq, Config)]
struct RecipientSection {
    /// Имя.
    name: String,
    /// Адрес.
    address: String,
}

/// Лабораторная конфигурация уведомлений.
#[derive(Debug, Clone, PartialEq, Config)]
struct NotifyConfig {
    /// Порт прослушивания.
    port: i32,
    /// Таймаут отправки.
    timeout: Duration,
    /// Режим доставки.
    delivery: Delivery,
    /// Канал: courier или pickup.
    channel: Delivery,
    /// Хранилище вложений.
    storage: Option<StorageSection>,
    /// Получатели.
    recipients: Vec<RecipientSection>,
    /// Метки по окружениям.
    labels: BTreeMap<String, String>,
    /// Пароль сервера.
    password: String,
    /// Секретные ключи по сервисам.
    secrets: BTreeMap<String, String>,
    /// Последнее сообщение.
    message: String,
}

impl Default for NotifyConfig {
    fn default() -> Self {
        Self {
            port: 4200,
            timeout: Duration::from_secs(30),
            delivery: Delivery::Post,
            channel: Delivery::Courier,
            storage: None,
            recipients: Vec::new(),
            labels: BTreeMap::new(),
            password: String::new(),
            secrets: BTreeMap::new(),
            message: String::new(),
        }
    }
}

/// Текущие значения уведомлений для снимков выгрузки и статуса.
fn filled_notify() -> NotifyConfig {
    NotifyConfig {
        port: 8443,
        timeout: Duration::from_secs(90),
        delivery: Delivery::Pickup,
        channel: Delivery::Post,
        storage: Some(StorageSection {
            directory: "/var/lib/attachments".to_owned(),
            limit: 1_073_741_824,
        }),
        recipients: vec![RecipientSection {
            name: "ops".to_owned(),
            address: "ops@example.com".to_owned(),
        }],
        labels: BTreeMap::from([
            ("team".to_owned(), "infra".to_owned()),
            ("tier".to_owned(), "gold".to_owned()),
        ]),
        password: "hunter2".to_owned(),
        secrets: BTreeMap::from([("api".to_owned(), "key-123".to_owned())]),
        message: "строка\nещё\tс табуляцией".to_owned(),
    }
}

bitflags! {
    /// Слои, которые строит индекс.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    struct Layers: u8 {
        /// Ничего.
        const None = 0;
        /// Карта групп.
        const GroupMap = 1;
        /// Метаданные документов.
        const DocMeta = 2;
        /// Словарь.
        const DocDic = 4;
        /// Всё.
        const All = 7;
    }
}

flags!(Layers);

/// Юлианский день даты `2024-01-02`.
const DAY: i32 = 2_460_312;

/// Лабораторная модель скаляров и флагов.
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
    /// Что строить: например, groupMap или docDic.
    build: Layers,
    /// Праздники.
    holidays: Vec<Date>,
    /// Отпечатки по именам.
    hashes: BTreeMap<String, Hash128>,
    /// Необязательные слои.
    optional: Option<Layers>,
    /// Корневой каталог. Без него служба не стартует.
    #[config(required)]
    directory: Option<String>,
    /// Хранилище файлов.
    #[config(required)]
    storage: Option<StorageSection>,
    /// Режим доставки.
    #[config(required)]
    delivery: Option<Delivery>,
}

impl Default for ValuesConfig {
    fn default() -> Self {
        Self {
            id: Uuid::nil(),
            hash: Hash128::ZERO,
            header: HexBytes::default(),
            since: Date::from_julian_day(DAY).unwrap_or(Date::MIN),
            at: Time::MIDNIGHT,
            moment: Timestamp::UNIX_EPOCH,
            layers: Layers::GroupMap | Layers::DocMeta,
            build: Layers::empty(),
            holidays: Vec::new(),
            hashes: BTreeMap::new(),
            optional: None,
            directory: None,
            storage: None,
            delivery: None,
        }
    }
}

/// Текущие значения скаляров для снимков выгрузки и статуса.
fn filled_values() -> ValuesConfig {
    ValuesConfig {
        id: Uuid::parse_str("01234567-89ab-cdef-0123-456789abcdef").unwrap_or_else(|_| Uuid::nil()),
        hash: Hash128::from(0xDEADBEEF_u128),
        header: HexBytes::from(vec![0x50, 0x4B, 0x03]),
        since: Date::from_julian_day(DAY).unwrap_or(Date::MIN),
        at: Time::from_hms(15, 4, 5).unwrap_or(Time::MIDNIGHT),
        moment: Timestamp::from_unix_seconds(1_704_164_645).unwrap_or(Timestamp::UNIX_EPOCH),
        layers: Layers::All,
        build: Layers::None,
        holidays: vec![
            Date::from_julian_day(DAY).unwrap_or(Date::MIN),
            Date::from_julian_day(DAY + 1).unwrap_or(Date::MIN),
        ],
        hashes: BTreeMap::from([("main".to_owned(), Hash128::from(0xDEADBEEF_u128))]),
        optional: Some(Layers::DocDic),
        directory: Some("/var/lib".to_owned()),
        storage: Some(StorageSection::default()),
        delivery: Some(Delivery::Post),
    }
}

/// Хозяин секции-расширения.
#[derive(Debug, Clone, Default, PartialEq, Config)]
struct DemoHostConfig {
    /// Имя инстанса.
    name: String,
}

/// Секция-расширение хозяина.
#[derive(Debug, Clone, Default, PartialEq, Config)]
struct DemoExtraConfig {
    /// Адрес сервиса.
    address: String,
}

impl ExtraSection for DemoExtraConfig {
    type Host = DemoHostConfig;
}

/// Внутренняя секция с секретным именем.
#[derive(Debug, Clone, Default, PartialEq, Config)]
struct SecretSection {
    /// Внутреннее значение.
    inner: String,
}

/// Лабораторная модель секретных полей разных форм.
#[derive(Debug, Clone, Default, PartialEq, Config)]
struct SecretFormsConfig {
    /// Секретный раздел.
    secret_section: SecretSection,
    /// Секретный словарь.
    secret_map: BTreeMap<String, String>,
    /// Необязательный секрет.
    optional_secret: Option<String>,
    /// Открытое поле.
    plain: String,
}

/// Лабораторная модель переноса комментариев.
#[derive(Debug, Clone, PartialEq, Config)]
struct CommentsConfig {
    /// Комментарий из нескольких предложений, который заведомо не помещается в одну строку рядом
    /// со значением и потому обязан разбиться на несколько строк с выравниванием продолжения
    /// под началом комментария.
    wrapped: String,
    /// Комментарий с тем же переносом по словам, но при длинном значении: под строкой не остаётся
    /// места, поэтому весь комментарий выносится строками над значением на всю ширину файла.
    above: String,
    /// Короткий.
    short: i32,
}

impl Default for CommentsConfig {
    fn default() -> Self {
        Self {
            wrapped: "значение".to_owned(),
            above: "x".repeat(150),
            short: 7,
        }
    }
}

/// Лабораторная модель экранирования строк.
#[derive(Debug, Clone, PartialEq, Config)]
struct StringsConfig {
    /// Пустая строка.
    empty: String,
    /// Пробелы по краям.
    padded: String,
    /// Кавычка внутри.
    quoted: String,
    /// Двойные кавычки внутри.
    dquoted: String,
    /// Слово null.
    null_word: String,
    /// Перевод строки в конце.
    trailing_newline: String,
    /// Перевод строки в начале.
    leading_newline: String,
    /// Табуляция внутри.
    tabbed: String,
    /// Звёздочка в начале.
    glob: String,
    /// Амперсанд в начале.
    reference: String,
    /// Двоеточие с пробелом внутри.
    mapping: String,
    /// Двоеточие в конце.
    header: String,
}

impl Default for StringsConfig {
    fn default() -> Self {
        Self {
            empty: String::new(),
            padded: "  текст  ".to_owned(),
            quoted: "it's".to_owned(),
            dquoted: "say \"hi\"".to_owned(),
            null_word: "null".to_owned(),
            trailing_newline: "l1\nl2\n".to_owned(),
            leading_newline: "\nl1".to_owned(),
            tabbed: "a\tb".to_owned(),
            glob: "*.txt".to_owned(),
            reference: "&amp".to_owned(),
            mapping: "a: b".to_owned(),
            header: "key:".to_owned(),
        }
    }
}

/// Лабораторная модель последовательностей.
#[derive(Debug, Clone, PartialEq, Config)]
struct ListsConfig {
    /// Скаляры в строку.
    scalars: Vec<String>,
    /// Числа в строку.
    numbers: Vec<i32>,
    /// Значения с пропусками.
    sparse: Vec<Option<String>>,
    /// Пустая.
    empty: Vec<String>,
    /// Секции блоком.
    sections: Vec<RecipientSection>,
    /// Вложенные последовательности.
    matrix: Vec<Vec<i32>>,
}

impl Default for ListsConfig {
    fn default() -> Self {
        Self {
            scalars: vec!["a".to_owned(), "b".to_owned()],
            numbers: vec![1, 2, 3],
            sparse: vec![Some("a".to_owned()), None, Some("b".to_owned())],
            empty: Vec::new(),
            sections: vec![
                RecipientSection {
                    name: "ops".to_owned(),
                    address: "ops@example.com".to_owned(),
                },
                RecipientSection::default(),
            ],
            matrix: vec![vec![1, 2], vec![3]],
        }
    }
}

/// Лабораторная модель словарей.
#[derive(Debug, Clone, PartialEq, Config)]
struct MapsConfig {
    /// Скаляры.
    scalars: BTreeMap<String, String>,
    /// Секции.
    sections: BTreeMap<String, StorageSection>,
    /// Значения с пропусками.
    optional: BTreeMap<String, Option<i32>>,
    /// Пустой.
    empty: BTreeMap<String, String>,
}

impl Default for MapsConfig {
    fn default() -> Self {
        Self {
            scalars: BTreeMap::from([
                ("alpha".to_owned(), "1".to_owned()),
                ("beta".to_owned(), "2".to_owned()),
            ]),
            sections: BTreeMap::from([
                (
                    "main".to_owned(),
                    StorageSection {
                        directory: "/var/lib/main".to_owned(),
                        limit: 512,
                    },
                ),
                ("spare".to_owned(), StorageSection::default()),
            ]),
            optional: BTreeMap::from([("yes".to_owned(), Some(1)), ("no".to_owned(), None)]),
            empty: BTreeMap::new(),
        }
    }
}

#[test]
fn defaults_match_the_snapshot() -> TestResult {
    snapshot("notify-default", &render_default::<NotifyConfig>())
}

#[test]
fn sample_matches_the_snapshot() -> TestResult {
    snapshot("notify-sample", &render_sample::<NotifyConfig>())
}

#[test]
fn values_match_the_snapshot() -> TestResult {
    snapshot("notify-render", &render(&filled_notify()))
}

#[test]
fn status_matches_the_snapshot() -> TestResult {
    snapshot("notify-status", &status(&filled_notify()))
}

#[test]
fn status_of_defaults_matches_the_snapshot() -> TestResult {
    snapshot("notify-status-defaults", &status(&NotifyConfig::default()))
}

#[test]
fn comments_match_the_snapshot() -> TestResult {
    snapshot("comments-default", &render_default::<CommentsConfig>())
}

#[test]
fn strings_match_the_snapshot() -> TestResult {
    snapshot("strings-default", &render_default::<StringsConfig>())
}

#[test]
fn lists_match_the_snapshot() -> TestResult {
    snapshot("lists-default", &render_default::<ListsConfig>())
}

#[test]
fn lists_sample_matches_the_snapshot() -> TestResult {
    snapshot("lists-sample", &render_sample::<ListsConfig>())
}

#[test]
fn maps_match_the_snapshot() -> TestResult {
    snapshot("maps-default", &render_default::<MapsConfig>())
}

#[test]
fn global_defaults_match_the_snapshot() -> TestResult {
    let global = Global::new()
        .with::<NotifyConfig>()
        .with::<Extensible<DemoHostConfig, (Option<DemoExtraConfig>, ())>>();
    snapshot("global-default", &global.render_default())
}

#[test]
fn global_sample_matches_the_snapshot() -> TestResult {
    let global = Global::new()
        .with::<NotifyConfig>()
        .with::<Extensible<DemoHostConfig, (Option<DemoExtraConfig>, ())>>();
    snapshot("global-sample", &global.render_sample())
}

#[test]
fn render_hides_secret_section_and_secret_dictionary_entirely() -> TestResult {
    let value = SecretFormsConfig {
        secret_section: SecretSection {
            inner: "спрятано".to_owned(),
        },
        secret_map: BTreeMap::from([("api".to_owned(), "ключ".to_owned())]),
        optional_secret: Some("тоже спрятано".to_owned()),
        plain: "видно".to_owned(),
    };
    let text = render(&value);
    assert!(text.contains("secretSection: '*****'"), "{text}");
    assert!(text.contains("secretMap: '*****'"), "{text}");
    assert!(text.contains("optionalSecret: '*****'"), "{text}");
    assert!(text.contains("plain: видно"), "{text}");
    assert!(!text.contains("спрятано"), "{text}");
    assert!(!text.contains("ключ"), "{text}");
    assert!(!text.contains("inner"), "{text}");
    Ok(())
}

#[test]
fn render_keeps_absent_secret_value_visible() -> TestResult {
    let text = render(&SecretFormsConfig::default());
    // Отсутствующее значение (`~`) секретом не считается и остаётся видимым; заданные по
    // умолчанию секретные раздел и словарь скрываются, их внутренности не пишутся.
    assert!(text.contains("optionalSecret: ~"), "{text}");
    assert!(text.contains("secretSection: '*****'"), "{text}");
    assert!(text.contains("secretMap: '*****'"), "{text}");
    assert!(!text.contains("inner"), "{text}");
    Ok(())
}

/// Конфигурация со строками, которые нельзя записать как есть.
#[derive(Debug, Clone, PartialEq, Config)]
struct TrickyConfig {
    /// Файлы: внутри запятая, решётка, звёздочка и слово `NULL`.
    files: Vec<String>,
    /// Заметки: первая — многострочная.
    notes: Vec<String>,
    /// Слово `Null` как текст.
    null_word: String,
}

impl Default for TrickyConfig {
    fn default() -> Self {
        Self {
            files: vec![
                "a,b".to_owned(),
                "c#d".to_owned(),
                "*.cs".to_owned(),
                "NULL".to_owned(),
            ],
            notes: vec!["первая\nвторая\n".to_owned(), "x".to_owned()],
            null_word: "Null".to_owned(),
        }
    }
}

#[test]
fn written_text_reads_back_with_the_same_values() -> TestResult {
    let text = render_default::<TrickyConfig>();
    assert!(
        text.contains("files: ['a,b', 'c#d', '*.cs', 'NULL']"),
        "{text}"
    );
    assert!(text.contains("nullWord: 'Null'"), "{text}");
    assert!(text.contains("\n- |2+\n  первая\n  вторая\n- x"), "{text}");

    let sandbox = tempfile::tempdir()?;
    fs::create_dir_all(sandbox.path().join("Configs"))?;
    fs::write(sandbox.path().join("Configs/Tricky.yaml"), &text)?;
    let loaded = load::<TrickyConfig>(&Source::directory(sandbox.path()))?;
    assert_eq!(loaded.value, TrickyConfig::default());
    Ok(())
}

#[test]
fn scalars_defaults_match_the_snapshot() -> TestResult {
    snapshot("values-default", &render_default::<ValuesConfig>())
}

#[test]
fn scalars_sample_matches_the_snapshot() -> TestResult {
    snapshot("values-sample", &render_sample::<ValuesConfig>())
}

#[test]
fn scalars_values_match_the_snapshot() -> TestResult {
    snapshot("values-render", &render(&filled_values()))
}

#[test]
fn scalars_status_matches_the_snapshot() -> TestResult {
    snapshot("values-status", &status(&filled_values()))
}

#[test]
fn written_scalars_read_back_with_the_same_values() -> TestResult {
    // Все обязательные поля заданы: выгрузка читается обратно теми же значениями и тем же текстом.
    let filled = filled_values();
    let text = render(&filled);
    assert!(text.contains("directory: /var/lib #"), "{text}");
    let sandbox = tempfile::tempdir()?;
    fs::create_dir_all(sandbox.path().join("Configs"))?;
    fs::write(sandbox.path().join("Configs/Values.yaml"), &text)?;
    let loaded = load::<ValuesConfig>(&Source::directory(sandbox.path()))?;
    assert_eq!(loaded.value, filled);
    assert_eq!(render(&loaded.value), text);

    // Сброшенное в файле обязательное поле — ошибка с описанием поля.
    let cleared = text.replace("directory: /var/lib", "directory: ~");
    fs::write(sandbox.path().join("Configs/Values.yaml"), &cleared)?;
    let problems = load::<ValuesConfig>(&Source::directory(sandbox.path()))
        .err()
        .ok_or("the configuration is accepted")?;
    assert_eq!(
        problems.iter().map(ToString::to_string).collect::<Vec<_>>(),
        [
            "directory: the field is required, but the value is not set — Корневой каталог. Без него \
          служба не стартует."
        ]
    );
    Ok(())
}

#[test]
fn rendered_defaults_with_missing_required_fields_are_rejected() -> TestResult {
    // Умолчания и образец выгружаются с незаданными обязательными полями — такая конфигурация
    // не читается, и ошибки называют все три поля.
    let mut sample = ValuesConfig::default();
    sample.fill();
    assert!(
        sample.storage.is_none(),
        "the sample must not fill a required field"
    );
    for text in [
        render_default::<ValuesConfig>(),
        render_sample::<ValuesConfig>(),
    ] {
        assert_eq!(text.matches("[required]").count(), 3, "{text}");
        let sandbox = tempfile::tempdir()?;
        fs::create_dir_all(sandbox.path().join("Configs"))?;
        fs::write(sandbox.path().join("Configs/Values.yaml"), &text)?;
        let problems = load::<ValuesConfig>(&Source::directory(sandbox.path()))
            .err()
            .ok_or("the configuration is accepted")?;
        assert_eq!(problems.len(), 3, "{problems}");
    }
    Ok(())
}
