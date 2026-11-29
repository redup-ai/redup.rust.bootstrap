//! Тесты-снимки страниц и проверки экранирования.

// В тестах `unwrap`/`expect` допустимы.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use redup_abstractions::{DependencyActivity, DependencyInfo, DependencyState, Phase};

use super::{Config, Info, Load, Memory, Module, Page, Service, render};

/// Нулевая нагрузка.
fn idle() -> Load {
    Load {
        one_minute: 0.0,
        five_minutes: 0.0,
        fifteen_minutes: 0.0,
    }
}

/// Фиксированные сведения для снимков: два модуля и одна конфигурация.
fn fixture() -> Info {
    Info {
        service: Service {
            name: "demo".to_string(),
            version: "1.2.3".to_string(),
        },
        platform_version: "0.1.0".to_string(),
        hostname: "host-1".to_string(),
        instance_id: "0189d3b2-7c1d-7333-8b1e-2f6d9a0c4e51".to_string(),
        uptime: Duration::from_secs(3723),
        state: "Running".to_string(),
        readiness: Phase::Serving,
        liveness: Phase::Serving,
        load: [
            Load {
                one_minute: 1.5,
                five_minutes: 0.75,
                fifteen_minutes: 0.25,
            },
            Load {
                one_minute: 2.0,
                five_minutes: 1.5,
                fifteen_minutes: 1.0,
            },
            Load {
                one_minute: 0.125,
                five_minutes: 0.5,
                fifteen_minutes: 0.875,
            },
        ],
        memory: Memory {
            resident_bytes: Some(277_348_352),
            container_limit_bytes: Some(536_870_912),
        },
        cpus: 8,
        modules: vec![
            Module {
                name: "core".to_string(),
                phase: Phase::Serving,
                problems: vec![("warmup".to_string(), "идёт прогрев кэша".to_string())],
                dependencies: vec![
                    (
                        "storage".to_string(),
                        DependencyInfo::new(
                            DependencyState::Up,
                            DependencyActivity::Active,
                            true,
                            None,
                        ),
                    ),
                    (
                        "queue".to_string(),
                        DependencyInfo::new(
                            DependencyState::Down,
                            DependencyActivity::Placebo,
                            false,
                            Some("connection refused".to_string()),
                        ),
                    ),
                ],
                details: vec![
                    ("потоков".to_string(), "4".to_string()),
                    ("буфер".to_string(), "16 МиБ".to_string()),
                ],
                config: Some("core".to_string()),
            },
            Module {
                name: "aux".to_string(),
                phase: Phase::Starting,
                problems: Vec::new(),
                dependencies: Vec::new(),
                details: Vec::new(),
                config: None,
            },
        ],
        configs: vec![Config {
            name: "core".to_string(),
            text: "listen = \"0.0.0.0:8080\"\nverbose = true".to_string(),
            warnings: vec!["ключ «retry» устарел".to_string()],
        }],
    }
}

/// Сведения с именами и текстами из разметки: они не должны порождать теги.
fn hostile() -> Info {
    Info {
        service: Service {
            name: "svc".to_string(),
            version: "0.1".to_string(),
        },
        platform_version: "0.1.0".to_string(),
        hostname: "h".to_string(),
        instance_id: "i".to_string(),
        uptime: Duration::from_secs(0),
        state: "Running".to_string(),
        readiness: Phase::Serving,
        liveness: Phase::Unknown,
        load: [idle(), idle(), idle()],
        memory: Memory {
            resident_bytes: None,
            container_limit_bytes: Some(1024),
        },
        cpus: 1,
        modules: vec![Module {
            name: "a<b&c\"д'е".to_string(),
            phase: Phase::Serving,
            problems: vec![(
                "probe<1".to_string(),
                "<script>alert(1)</script>".to_string(),
            )],
            dependencies: vec![(
                "db".to_string(),
                DependencyInfo::new(
                    DependencyState::Down,
                    DependencyActivity::Placebo,
                    false,
                    Some("<script>x</script> & \"y\"".to_string()),
                ),
            )],
            details: vec![("k<ey>".to_string(), "v&v".to_string())],
            config: Some("cfg<x>".to_string()),
        }],
        configs: vec![Config {
            name: "cfg<x>".to_string(),
            text: "<top> && \"quotes\" 'single'\n<done>".to_string(),
            warnings: vec!["<warn> & \"я\"".to_string()],
        }],
    }
}

/// Сведения с пробелами и слэшем в именах: они должны кодироваться в адресах.
fn awkward() -> Info {
    Info {
        service: Service {
            name: "svc".to_string(),
            version: "0.1".to_string(),
        },
        platform_version: "0.1.0".to_string(),
        hostname: "h".to_string(),
        instance_id: "i".to_string(),
        uptime: Duration::from_secs(0),
        state: "Running".to_string(),
        readiness: Phase::Serving,
        liveness: Phase::Serving,
        load: [idle(), idle(), idle()],
        memory: Memory {
            resident_bytes: Some(1),
            container_limit_bytes: None,
        },
        cpus: 1,
        modules: vec![Module {
            name: "my mod/ule".to_string(),
            phase: Phase::Serving,
            problems: Vec::new(),
            dependencies: Vec::new(),
            details: Vec::new(),
            config: None,
        }],
        configs: vec![Config {
            name: "my cfg/x".to_string(),
            text: "key = value".to_string(),
            warnings: Vec::new(),
        }],
    }
}

#[test]
fn index_page_matches_snapshot() {
    let expected = r#"<!DOCTYPE html>
<html lang="ru">
<head>
<meta charset="utf-8">
<title>demo</title>
<style>
body { font-family: system-ui, sans-serif; margin: 1rem; }
h1 { font-size: 1.4rem; }
h2 { font-size: 1.1rem; margin-top: 1.5rem; }
table { border-collapse: collapse; margin: 0.5rem 0; }
th, td { border: 1px solid #999; padding: 0.2rem 0.5rem; text-align: left; vertical-align: top; }
th { background: #f2f2f2; }
ul { margin: 0.5rem 0; }
pre { background: #f7f7f7; border: 1px solid #ccc; margin: 0.5rem 0; padding: 0.5rem; overflow-x: auto; }
footer { margin-top: 2rem; color: #666; font-size: 0.85rem; }
</style>
</head>
<body>
<h1>demo</h1>
<h2>Сведения</h2>
<table>
<tr><th>Показатель</th><th>Значение</th></tr>
<tr><td>Версия</td><td>1.2.3</td></tr>
<tr><td>Платформа</td><td>0.1.0</td></tr>
<tr><td>Идентификатор инстанса</td><td>0189d3b2-7c1d-7333-8b1e-2f6d9a0c4e51</td></tr>
<tr><td>Узел</td><td>host-1</td></tr>
<tr><td>Процессоров</td><td>8</td></tr>
<tr><td>Время работы</td><td>1ч 02м 03с</td></tr>
<tr><td>Состояние</td><td>Running</td></tr>
<tr><td>Готовность</td><td><a href="/readyz">Serving</a></td></tr>
<tr><td>Живость</td><td><a href="/livez">Serving</a></td></tr>
<tr><td>Память</td><td>264,5 МиБ — 512,0 МиБ</td></tr>
</table>
<h2>Нагрузка</h2>
<table>
<tr><th>Вид</th><th>1 мин</th><th>5 мин</th><th>15 мин</th></tr>
<tr><td>Входящие</td><td>1,500</td><td>0,750</td><td>0,250</td></tr>
<tr><td>Исходящие</td><td>2,000</td><td>1,500</td><td>1,000</td></tr>
<tr><td>Фоновая работа</td><td>0,125</td><td>0,500</td><td>0,875</td></tr>
</table>
<h2>Модули</h2>
<table>
<tr><th>Модуль</th><th>Фаза</th><th>Проблемы</th><th>Готовность</th></tr>
<tr><td><a href="/info/core">core</a></td><td>Serving</td><td>1</td><td><a href="/readyz/core">Serving</a></td></tr>
<tr><td><a href="/info/aux">aux</a></td><td>Starting</td><td>—</td><td><a href="/readyz/aux">Starting</a></td></tr>
</table>
<h2>Зависимости</h2>
<table>
<tr><th>Модуль</th><th>Зависимость</th><th>Состояние</th><th>Наблюдение</th><th>Влияет на фазу</th><th>Последняя ошибка</th></tr>
<tr><td>core</td><td>storage</td><td>Up</td><td>Active</td><td>да</td><td>—</td></tr>
<tr><td>core</td><td>queue</td><td>Down</td><td>Placebo</td><td>нет</td><td>connection refused</td></tr>
</table>
<h2>Конфигурации</h2>
<ul>
<li><a href="/config/core">core</a></li>
</ul>
<footer>redup-bootstrap 0.1.0</footer>
</body>
</html>
"#;
    assert_eq!(render(Page::Index, &fixture()), Some(expected.to_string()));
}

#[test]
fn module_page_matches_snapshot() {
    let expected = r#"<!DOCTYPE html>
<html lang="ru">
<head>
<meta charset="utf-8">
<title>Модуль core</title>
<style>
body { font-family: system-ui, sans-serif; margin: 1rem; }
h1 { font-size: 1.4rem; }
h2 { font-size: 1.1rem; margin-top: 1.5rem; }
table { border-collapse: collapse; margin: 0.5rem 0; }
th, td { border: 1px solid #999; padding: 0.2rem 0.5rem; text-align: left; vertical-align: top; }
th { background: #f2f2f2; }
ul { margin: 0.5rem 0; }
pre { background: #f7f7f7; border: 1px solid #ccc; margin: 0.5rem 0; padding: 0.5rem; overflow-x: auto; }
footer { margin-top: 2rem; color: #666; font-size: 0.85rem; }
</style>
</head>
<body>
<h1>Модуль core</h1>
<p>Фаза: Serving</p>
<h2>Проблемы</h2>
<ul>
<li>warmup: идёт прогрев кэша</li>
</ul>
<h2>Зависимости</h2>
<table>
<tr><th>Зависимость</th><th>Состояние</th><th>Наблюдение</th><th>Влияет на фазу</th><th>Последняя ошибка</th></tr>
<tr><td>storage</td><td>Up</td><td>Active</td><td>да</td><td>—</td></tr>
<tr><td>queue</td><td>Down</td><td>Placebo</td><td>нет</td><td>connection refused</td></tr>
</table>
<h2>Сведения</h2>
<table>
<tr><th>Ключ</th><th>Значение</th></tr>
<tr><td>потоков</td><td>4</td></tr>
<tr><td>буфер</td><td>16 МиБ</td></tr>
</table>
<p><a href="/config/core">Конфигурация: core</a></p>
<p><a href="/info">К сведениям службы</a></p>
<footer>redup-bootstrap 0.1.0</footer>
</body>
</html>
"#;
    assert_eq!(
        render(Page::Module("core"), &fixture()),
        Some(expected.to_string())
    );
}

#[test]
fn module_page_without_extras_matches_snapshot() {
    let expected = r#"<!DOCTYPE html>
<html lang="ru">
<head>
<meta charset="utf-8">
<title>Модуль aux</title>
<style>
body { font-family: system-ui, sans-serif; margin: 1rem; }
h1 { font-size: 1.4rem; }
h2 { font-size: 1.1rem; margin-top: 1.5rem; }
table { border-collapse: collapse; margin: 0.5rem 0; }
th, td { border: 1px solid #999; padding: 0.2rem 0.5rem; text-align: left; vertical-align: top; }
th { background: #f2f2f2; }
ul { margin: 0.5rem 0; }
pre { background: #f7f7f7; border: 1px solid #ccc; margin: 0.5rem 0; padding: 0.5rem; overflow-x: auto; }
footer { margin-top: 2rem; color: #666; font-size: 0.85rem; }
</style>
</head>
<body>
<h1>Модуль aux</h1>
<p>Фаза: Starting</p>
<h2>Проблемы</h2>
<p>проблем нет</p>
<h2>Зависимости</h2>
<p>зависимостей нет</p>
<h2>Сведения</h2>
<p>сведений нет</p>
<p><a href="/info">К сведениям службы</a></p>
<footer>redup-bootstrap 0.1.0</footer>
</body>
</html>
"#;
    assert_eq!(
        render(Page::Module("aux"), &fixture()),
        Some(expected.to_string())
    );
}

#[test]
fn configs_page_matches_snapshot() {
    let expected = r#"<!DOCTYPE html>
<html lang="ru">
<head>
<meta charset="utf-8">
<title>Конфигурации</title>
<style>
body { font-family: system-ui, sans-serif; margin: 1rem; }
h1 { font-size: 1.4rem; }
h2 { font-size: 1.1rem; margin-top: 1.5rem; }
table { border-collapse: collapse; margin: 0.5rem 0; }
th, td { border: 1px solid #999; padding: 0.2rem 0.5rem; text-align: left; vertical-align: top; }
th { background: #f2f2f2; }
ul { margin: 0.5rem 0; }
pre { background: #f7f7f7; border: 1px solid #ccc; margin: 0.5rem 0; padding: 0.5rem; overflow-x: auto; }
footer { margin-top: 2rem; color: #666; font-size: 0.85rem; }
</style>
</head>
<body>
<h1>Конфигурации</h1>
<ul>
<li><a href="/config/core">core</a></li>
</ul>
<p><a href="/info">К сведениям службы</a></p>
<footer>redup-bootstrap 0.1.0</footer>
</body>
</html>
"#;
    assert_eq!(
        render(Page::Configs, &fixture()),
        Some(expected.to_string())
    );
}

#[test]
fn config_page_matches_snapshot() {
    let expected = r#"<!DOCTYPE html>
<html lang="ru">
<head>
<meta charset="utf-8">
<title>Конфигурация core</title>
<style>
body { font-family: system-ui, sans-serif; margin: 1rem; }
h1 { font-size: 1.4rem; }
h2 { font-size: 1.1rem; margin-top: 1.5rem; }
table { border-collapse: collapse; margin: 0.5rem 0; }
th, td { border: 1px solid #999; padding: 0.2rem 0.5rem; text-align: left; vertical-align: top; }
th { background: #f2f2f2; }
ul { margin: 0.5rem 0; }
pre { background: #f7f7f7; border: 1px solid #ccc; margin: 0.5rem 0; padding: 0.5rem; overflow-x: auto; }
footer { margin-top: 2rem; color: #666; font-size: 0.85rem; }
</style>
</head>
<body>
<h1>Конфигурация core</h1>
<h2>Предупреждения</h2>
<ul>
<li>ключ «retry» устарел</li>
</ul>
<h2>Текст</h2>
<pre>listen = &quot;0.0.0.0:8080&quot;
verbose = true</pre>
<p><a href="/info">К сведениям службы</a></p>
<footer>redup-bootstrap 0.1.0</footer>
</body>
</html>
"#;
    assert_eq!(
        render(Page::Config("core"), &fixture()),
        Some(expected.to_string())
    );
}

#[test]
fn unknown_names_give_none() {
    let info = fixture();
    assert_eq!(render(Page::Module("нет такого"), &info), None);
    assert_eq!(render(Page::Module(""), &info), None);
    assert_eq!(render(Page::Config("нет такого"), &info), None);
    assert_eq!(render(Page::Config(""), &info), None);
    assert_eq!(render(Page::Module("CORE"), &info), None);
}

#[test]
fn hostile_texts_do_not_create_tags() {
    let info = hostile();
    let escaped_name = "a&lt;b&amp;c&quot;д&#39;е";
    let encoded_name = "a%3Cb%26c%22%D0%B4%27%D0%B5";

    let index = render(Page::Index, &info).expect("страница сведений");
    assert!(index.contains(escaped_name), "имя модуля в тексте");
    assert!(
        index.contains(&format!("/info/{encoded_name}")),
        "адрес карточки модуля"
    );
    assert!(
        index.contains(&format!("/readyz/{encoded_name}")),
        "адрес проверки модуля"
    );
    assert!(
        index.contains("&lt;script&gt;x&lt;/script&gt; &amp; &quot;y&quot;"),
        "ошибка зависимости экранирована"
    );
    assert!(index.contains("<td>неизвестна</td>"), "память без сведений");
    assert!(!index.contains("<script>"), "нет сырого сценария");

    let page = render(Page::Module("a<b&c\"д'е"), &info);
    let module = page.expect("страница модуля");
    assert!(
        module.contains(&format!("<h1>Модуль {escaped_name}</h1>")),
        "имя в заголовке"
    );
    assert!(
        module.contains("<li>probe&lt;1: &lt;script&gt;alert(1)&lt;/script&gt;</li>"),
        "проблема в списке"
    );
    assert!(module.contains("<td>k&lt;ey&gt;</td>"), "ключ сведений");
    assert!(module.contains("<td>v&amp;v</td>"), "значение сведений");
    assert!(
        module.contains("href=\"/config/cfg%3Cx%3E\""),
        "адрес конфигурации"
    );
    assert!(
        module.contains("Конфигурация: cfg&lt;x&gt;"),
        "имя конфигурации в тексте ссылки"
    );
    assert!(!module.contains("<script>"), "нет сырого сценария");

    let config = render(Page::Config("cfg<x>"), &info);
    let config = config.expect("страница конфигурации");
    assert!(
        config.contains("<h1>Конфигурация cfg&lt;x&gt;</h1>"),
        "имя в заголовке"
    );
    assert!(
        config.contains("<li>&lt;warn&gt; &amp; &quot;я&quot;</li>"),
        "предупреждение экранировано"
    );
    assert!(
        config.contains(
            "<pre>&lt;top&gt; &amp;&amp; &quot;quotes&quot; &#39;single&#39;\n&lt;done&gt;</pre>"
        ),
        "текст конфигурации экранирован"
    );
    assert!(!config.contains("<top>"), "нет сырой разметки");
}

#[test]
fn awkward_names_are_encoded_in_addresses() {
    let info = awkward();
    let index = render(Page::Index, &info).expect("страница сведений");
    assert!(
        index.contains("href=\"/info/my%20mod%2Fule\""),
        "карточка модуля"
    );
    assert!(
        index.contains("href=\"/readyz/my%20mod%2Fule\""),
        "проверка модуля"
    );
    assert!(
        index.contains("href=\"/config/my%20cfg%2Fx\""),
        "конфигурация"
    );
    assert!(index.contains(">my mod/ule</a>"), "имя в тексте ссылки");

    let module = render(Page::Module("my mod/ule"), &info);
    assert!(
        module
            .expect("страница модуля")
            .contains("<h1>Модуль my mod/ule</h1>"),
        "имя в заголовке без кодирования"
    );
    let config = render(Page::Config("my cfg/x"), &info);
    assert!(
        config
            .expect("страница конфигурации")
            .contains("<h1>Конфигурация my cfg/x</h1>"),
        "имя в заголовке без кодирования"
    );
}
