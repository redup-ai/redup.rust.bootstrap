//! Сценарии с настоящим процессом эталонной службы: сигналы, пробы, порядок остановки, метрики,
//! страницы сведений и журнал в двух форматах.

#![cfg(unix)]
#![allow(clippy::expect_used)]

use std::net::SocketAddr;
use std::process::Stdio;
use std::time::Duration;

use prometheus_parse::{Sample, Scrape, Value as MetricValue};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Настройки обработчика по умолчанию: дренаж мгновенный.
const WORKER: &str = "  drain: 0s\n";

const STARTUP: Duration = Duration::from_secs(20);

/// Версия службы из её манифеста.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Число модулей эталонной службы.
const MODULES: u64 = 3;

/// Уровни человекочитаемой строки с дополнением до ширины пять.
const HUMAN_LEVELS: [&str; 6] = ["TRACE", "DEBUG", "INFO ", "WARN ", "ERROR", "FATAL"];

/// Запущенная служба: процесс, строки её стандартного вывода и адрес слушателя.
struct Trial {
    child: tokio::process::Child,
    output: tokio::sync::mpsc::UnboundedReceiver<String>,
    address: SocketAddr,
    _directory: tempfile::TempDir,
    _lock: std::fs::File,
}

/// Межпроцессная очередь: тестовые бинарники trial запускаются параллельно.
fn lock_trial() -> std::fs::File {
    let path = std::env::temp_dir().join("redup-trial-tests.lock");
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .expect("the trial lock file");
    file.lock().expect("the trial lock");
    file
}

impl Trial {
    /// Останавливает служебный процесс, если тест окончен раньше.
    fn abort(&mut self) {
        let _ = self.child.start_kill();
    }
}

/// Запускает службу с настройками `worker` и без дополнительных секций платформы.
async fn start(worker: &str) -> Result<Trial> {
    start_with("", worker).await
}

/// Запускает службу с дополнительными секциями платформы `bootstrap` (отступ — два пробела)
/// и настройками `worker`; ждёт, пока служба начнёт отвечать на пробу.
async fn start_with(bootstrap: &str, worker: &str) -> Result<Trial> {
    let lock = lock_trial();
    let directory = tempfile::tempdir()?;
    let probe = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = probe.local_addr()?.port();
    drop(probe);
    let config = format!(
        "bootstrap:\n  rest:\n    host: 127.0.0.1\n    port: {port}\n{bootstrap}workerSettings:\n{worker}"
    );
    std::fs::write(directory.path().join("config.yaml"), config)?;
    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_trial"))
        .env("TRIAL_CONFIG", directory.path())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let stdout = child.stdout.take().ok_or("the output is not captured")?;
    let (sender, output) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let _ = sender.send(line);
        }
    });
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let deadline = tokio::time::Instant::now() + STARTUP;
    loop {
        if let Ok(reply) = get(address, "/livez").await
            && reply.status == 200
        {
            break;
        }
        if tokio::time::Instant::now() > deadline {
            return Err("the service did not start in time".into());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Ok(Trial {
        child,
        output,
        address,
        _directory: directory,
        _lock: lock,
    })
}

/// Посылает процессу сигнал.
fn signal(child: &tokio::process::Child, name: &str) -> Result<()> {
    let status = std::process::Command::new("kill")
        .args([
            "-s",
            name,
            &child.id().ok_or("the process has no id")?.to_string(),
        ])
        .status()?;
    if status.success() {
        return Ok(());
    }
    Err(format!("signal {name} was not delivered").into())
}

/// Останавливает службу сигналом `SIGTERM` и возвращает все строки её стандартного вывода.
async fn stop(trial: &mut Trial) -> Result<Vec<String>> {
    signal(&trial.child, "TERM")?;
    let status = tokio::time::timeout(STARTUP, trial.child.wait()).await??;
    assert_eq!(status.code(), Some(0), "the service did not stop cleanly");
    let mut lines = Vec::new();
    while let Some(line) = trial.output.recv().await {
        lines.push(line);
    }
    Ok(lines)
}

/// Ответ на GET по пути `path`.
async fn get(address: SocketAddr, path: &str) -> Result<Reply> {
    get_with(address, path, &[]).await
}

/// Ответ на GET с заголовками запроса: `headers` — пары имени и значения.
async fn get_with(address: SocketAddr, path: &str, headers: &[(&str, &str)]) -> Result<Reply> {
    let mut stream = tokio::net::TcpStream::connect(address).await?;
    let mut request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes()).await?;
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await?;
    let text = String::from_utf8(response)?;
    let (head, body) = text
        .split_once("\r\n\r\n")
        .ok_or("no header end in the response")?;
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .ok_or("no status line in the response")?
        .parse()?;
    let content_type = head
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .map_or_else(String::new, |(_, value)| value.trim().to_owned());
    Ok(Reply {
        status,
        content_type,
        body: body.to_owned(),
    })
}

/// Код, тип содержимого и тело ответа.
struct Reply {
    status: u16,
    content_type: String,
    body: String,
}

/// Читает вывод службы до конца и возвращает строки о событиях модулей.
async fn events(output: &mut tokio::sync::mpsc::UnboundedReceiver<String>) -> Vec<String> {
    let mut lines = Vec::new();
    while let Some(line) = output.recv().await {
        if line.starts_with("event: ") {
            lines.push(line);
        }
    }
    lines
}

/// Разбирает текст Prometheus независимым разборщиком.
fn scrape(body: &str) -> Result<Scrape> {
    Ok(Scrape::parse(body.lines().map(|line| {
        Ok::<String, std::io::Error>(line.to_owned())
    }))?)
}

/// Ряды выгрузки с именем `metric` и метками `labels`.
fn series<'a>(scrape: &'a Scrape, metric: &str, labels: &[(&str, &str)]) -> Vec<&'a Sample> {
    scrape
        .samples
        .iter()
        .filter(|sample| {
            sample.metric == metric
                && labels.iter().all(|(name, value)| {
                    sample
                        .labels
                        .get(name)
                        .is_some_and(|found| *found == **value)
                })
        })
        .collect()
}

/// Числовое значение единственного ряда метрики с метками `labels`.
fn number(scrape: &Scrape, metric: &str, labels: &[(&str, &str)]) -> f64 {
    let found = series(scrape, metric, labels);
    assert_eq!(found.len(), 1, "expected one series of {metric}");
    match found[0].value {
        MetricValue::Counter(value) | MetricValue::Gauge(value) | MetricValue::Untyped(value) => {
            value
        }
        _ => unreachable!("{metric} is not a number"),
    }
}

/// Признак метки времени `YYYY-MM-DDTHH:MM:SS.mmmZ` в начале строки.
fn timestamp_bytes(bytes: &[u8]) -> bool {
    const SEPARATORS: [(usize, u8); 7] = [
        (4, b'-'),
        (7, b'-'),
        (10, b'T'),
        (13, b':'),
        (16, b':'),
        (19, b'.'),
        (23, b'Z'),
    ];
    bytes.len() >= 24
        && SEPARATORS
            .iter()
            .all(|(position, sign)| bytes[*position] == *sign)
        && (0..24)
            .filter(|position| !SEPARATORS.iter().any(|(at, _)| at == position))
            .all(|position| bytes[position].is_ascii_digit())
}

/// Признак человекочитаемой строки: метка времени, уровень, колонки и текст.
fn is_human_line(line: &str) -> bool {
    let bytes = line.as_bytes();
    bytes.len() >= 40
        && timestamp_bytes(bytes)
        && bytes[24] == b' '
        && line
            .get(25..30)
            .is_some_and(|level| HUMAN_LEVELS.contains(&level))
        && bytes[30] == b' '
        && bytes[31] == b' '
        && bytes[38] == b' '
}

#[tokio::test]
async fn sigterm_stops_the_service_in_order() -> Result<()> {
    let mut trial = start(WORKER).await?;
    let reply = get(trial.address, "/readyz").await?;
    assert_eq!((reply.status, reply.body.as_str()), (200, "Success"));

    signal(&trial.child, "TERM")?;
    let status = tokio::time::timeout(STARTUP, trial.child.wait()).await??;

    assert_eq!(status.code(), Some(0));
    let events = events(&mut trial.output).await;
    let starts: Vec<&String> = events
        .iter()
        .filter(|line| line.ends_with(" start"))
        .collect();
    let stops: Vec<&String> = events
        .iter()
        .filter(|line| line.ends_with(" stop"))
        .collect();
    assert_eq!(starts, ["event: storage start", "event: worker start"]);
    assert_eq!(stops, ["event: worker stop", "event: storage stop"]);
    for point in ["event: storage drain", "event: worker drain"] {
        assert!(
            events.contains(&point.to_owned()),
            "{point} is missing: {events:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn readiness_falls_at_once_and_repeated_signal_exits_with_130() -> Result<()> {
    let mut trial = start("  drain: 30s\n").await?;
    assert_eq!(get(trial.address, "/readyz").await?.status, 200);

    signal(&trial.child, "TERM")?;
    let deadline = tokio::time::Instant::now() + STARTUP;
    let mut drained = false;
    while !drained || get(trial.address, "/readyz").await?.status != 503 {
        if let Ok(line) = trial.output.try_recv()
            && line == "event: worker drain"
        {
            drained = true;
        }
        if tokio::time::Instant::now() > deadline {
            trial.abort();
            return Err("the service did not start draining in time".into());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    signal(&trial.child, "TERM")?;
    let status = tokio::time::timeout(STARTUP, trial.child.wait()).await??;

    assert_eq!(status.code(), Some(130));
    Ok(())
}

#[tokio::test]
async fn service_without_grpc_answers_probes() -> Result<()> {
    let mut trial = start(WORKER).await?;

    for path in ["/readyz", "/livez", "/readyz/Storage", "/readyz/Worker"] {
        let reply = get(trial.address, path).await?;
        assert_eq!(
            (reply.status, reply.body.as_str()),
            (200, "Success"),
            "{path}"
        );
    }

    trial.abort();
    Ok(())
}

#[tokio::test]
async fn unavailable_neighbour_does_not_gate_by_default() -> Result<()> {
    let mut trial = start("  neighbour: /nonexistent/neighbour.flag\n").await?;
    tokio::time::sleep(Duration::from_millis(300)).await;

    let reply = get(trial.address, "/readyz").await?;
    assert_eq!((reply.status, reply.body.as_str()), (200, "Success"));

    trial.abort();
    Ok(())
}

/// Живая выгрузка `/metrics` разбирается как текст Prometheus и описывает службу.
#[tokio::test]
async fn metrics_are_exposed_for_scraping() -> Result<()> {
    let mut trial = start("  drain: 0s\n  tick: 20ms\n").await?;
    assert_eq!(get(trial.address, "/readyz").await?.status, 200);
    // Фоновая работа должна успеть попасть в счётчики нагрузки.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let reply = get(trial.address, "/metrics").await?;
    trial.abort();

    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.content_type,
        "text/plain; version=0.0.4; charset=utf-8"
    );
    let scrape = scrape(&reply.body)?;

    // Служба и платформа: версия службы в метке, версия платформы — отдельной меткой.
    assert_eq!(number(&scrape, "build_info", &[("version", VERSION)]), 1.0);
    assert_eq!(
        number(
            &scrape,
            "target_info",
            &[("service_name", "trial"), ("service_version", VERSION)],
        ),
        1.0
    );
    for metric in ["build_info", "target_info"] {
        let found = series(&scrape, metric, &[]);
        assert_eq!(found.len(), 1, "{metric}: {}", reply.body);
        assert!(
            found[0]
                .labels
                .get("bootstrap_version")
                .is_some_and(|version| !version.is_empty()),
            "{metric} without the platform version: {}",
            reply.body
        );
    }

    // Зависимость обработчика: в режиме `once` она переходит в `Up`, не дожидаясь пробы.
    let neighbour = [("module", "Worker"), ("dependency", "neighbour")];
    assert_eq!(number(&scrape, "dependency_state", &neighbour), 2.0);
    assert_eq!(number(&scrape, "dependency_up", &neighbour), 1.0);

    // Прикладная метрика службы и время фоновой работы в нагрузке.
    assert!(
        number(&scrape, "trial_job_processed_total", &[]) >= 1.0,
        "{}",
        reply.body
    );
    let worker = number(&scrape, "worker_load_total", &[]);
    assert!(worker > 0.0, "{}", reply.body);
    assert_eq!(number(&scrape, "incoming_load_total", &[]), 0.0);
    assert_eq!(number(&scrape, "outgoing_load_total", &[]), 0.0);
    assert_eq!(number(&scrape, "load_total", &[]), worker);
    assert_eq!(number(&scrape, "service_load_total", &[]), worker);

    // Память и процессорное время процесса.
    assert!(number(&scrape, "mem_working_set_bytes", &[]) > 0.0);
    assert!(number(&scrape, "process_resident_memory_bytes", &[]) > 0.0);
    assert!(number(&scrape, "process_cpu_seconds_total", &[]) >= 0.0);
    assert!(number(&scrape, "process_cpu_user_seconds_total", &[]) >= 0.0);
    assert!(number(&scrape, "process_cpu_system_seconds_total", &[]) >= 0.0);
    assert!(number(&scrape, "process_start_time_seconds", &[]) > 1.7e9);
    assert!(number(&scrape, "process_threads", &[]) >= 1.0);
    assert!(number(&scrape, "process_open_fds", &[]) >= 1.0);
    assert!(number(&scrape, "process_max_fds", &[]) > 0.0);

    // Запросы к пробам попали в гистограмму HTTP и в учёт путей инфраструктуры.
    for route in ["/livez", "/readyz"] {
        let labels = [
            ("http_request_method", "GET"),
            ("http_response_status_code", "200"),
            ("http_route", route),
            ("network_protocol_version", "1.1"),
            ("url_scheme", "http"),
        ];
        assert!(
            !series(
                &scrape,
                "http_server_request_duration_seconds_count",
                &labels
            )
            .is_empty(),
            "no series for {route}: {}",
            reply.body
        );
    }
    assert!(
        number(&scrape, "rest_call_count", &[]) >= 2.0,
        "{}",
        reply.body
    );
    Ok(())
}

/// Страницы сведений показывают службу, модули и конфигурации.
#[tokio::test]
async fn pages_describe_the_service() -> Result<()> {
    let mut trial = start(WORKER).await?;

    let reply = get(trial.address, "/info").await?;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.content_type, "text/html; charset=utf-8");
    assert!(reply.body.starts_with("<!DOCTYPE html>"), "{}", reply.body);
    for text in [
        "trial",
        VERSION,
        "/info/Worker",
        "/info/Storage",
        "/readyz/Worker",
        "/config/Bootstrap",
        "/config/WorkerSettings",
        "Нагрузка",
        "Модули",
        "Конфигурации",
    ] {
        assert!(
            reply.body.contains(text),
            "/info lacks {text}:\n{}",
            reply.body
        );
    }

    let reply = get(trial.address, "/info/Worker").await?;
    assert_eq!(reply.status, 200);
    for text in [
        "Модуль Worker",
        "проблем нет",
        "neighbour",
        "Up",
        "Completed",
        "drain",
        "tick",
        "/config/WorkerSettings",
    ] {
        assert!(
            reply.body.contains(text),
            "/info/Worker lacks {text}:\n{}",
            reply.body
        );
    }

    let reply = get(trial.address, "/config").await?;
    assert_eq!(
        (reply.status, reply.content_type.as_str()),
        (200, "text/html; charset=utf-8")
    );
    assert!(
        reply.body.contains("/config/Bootstrap") && reply.body.contains("/config/WorkerSettings"),
        "{}",
        reply.body
    );

    let reply = get(trial.address, "/config/WorkerSettings").await?;
    assert_eq!(reply.status, 200);
    for text in [
        "Конфигурация WorkerSettings",
        "предупреждений нет",
        "Drain",
        "Neighbour",
        "Tick",
    ] {
        assert!(
            reply.body.contains(text),
            "/config/WorkerSettings lacks {text}:\n{}",
            reply.body
        );
    }

    let reply = get(trial.address, "/config/Bootstrap").await?;
    assert_eq!(reply.status, 200);
    for text in [
        "Конфигурация Bootstrap",
        "Watchers",
        "Rest",
        "Logs",
        "Metrics",
        "Tracing",
    ] {
        assert!(
            reply.body.contains(text),
            "/config/Bootstrap lacks {text}:\n{}",
            reply.body
        );
    }

    for path in ["/info/Nobody", "/config/Nobody"] {
        let reply = get(trial.address, path).await?;
        assert_eq!(
            (reply.status, reply.content_type.as_str()),
            (404, "text/plain; charset=utf-8"),
            "{path}"
        );
        assert_eq!(reply.body, "Not found", "{path}");
    }

    trial.abort();
    Ok(())
}

/// Журнал в формате JSON: постоянные поля, свойства события и контекст запроса.
#[tokio::test]
async fn journal_writes_json_lines() -> Result<()> {
    let flag = tempfile::NamedTempFile::new()?;
    let worker = format!("  drain: 0s\n  neighbour: {}\n", flag.path().display());
    let mut trial = start_with("  logs:\n    level: debug\n    template: json\n", &worker).await?;
    assert_eq!(get(trial.address, "/readyz").await?.status, 200);
    let correlation = "6f107bf6-289b-4421-acee-40e1b9f5b4c9";
    let trace = "4bf92f3577b34da6a3ce929d0e0e4736";
    let reply = get_with(
        trial.address,
        "/readyz",
        &[
            ("X-Correlation-ID", correlation),
            (
                "traceparent",
                "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
            ),
        ],
    )
    .await?;
    assert_eq!(reply.status, 200);

    let lines = stop(&mut trial).await?;
    let journal: Vec<&String> = lines.iter().filter(|line| line.starts_with('{')).collect();
    assert!(journal.len() >= 5, "too few journal lines: {lines:?}");
    for line in &lines {
        assert!(
            line.starts_with("event: ") || line.starts_with('{'),
            "a line in an unexpected format: {line}"
        );
    }

    let mut parsed = Vec::with_capacity(journal.len());
    for line in &journal {
        let value: Value = serde_json::from_str(line)?;
        parsed.push(value);
    }
    for line in &parsed {
        for field in [
            "timestamp",
            "Level",
            "Logger",
            "Message",
            "Service",
            "EventProperties",
            "LogFormatVersion",
        ] {
            assert!(
                line.get(field).is_some(),
                "field {field} is missing: {line}"
            );
        }
        let timestamp = line["timestamp"].as_str().ok_or("a timestamp string")?;
        assert!(
            timestamp.len() == 24 && timestamp_bytes(timestamp.as_bytes()),
            "the timestamp format: {timestamp}"
        );
        assert_eq!(line["LogFormatVersion"], "1.0");
        assert_eq!(line["Service"]["Name"], "trial");
        assert_eq!(line["Service"]["Version"], VERSION);
        assert!(
            line["Service"]["Hostname"]
                .as_str()
                .is_some_and(|name| !name.is_empty()),
            "a hostname: {line}"
        );
        assert!(line["EventProperties"].is_object(), "{line}");
    }

    // Сборка и жизнь инстанса: свойства повторяются полями верхнего уровня.
    let running = parsed
        .iter()
        .find(|line| line["Message"] == "the instance is running")
        .ok_or("no message about the running instance")?;
    assert_eq!(running["EventProperties"]["service"], "trial");
    assert_eq!(running["EventProperties"]["version"], VERSION);
    assert_eq!(running["EventProperties"]["modules"], MODULES);
    assert_eq!(running["modules"], MODULES);
    let started: Vec<&str> = parsed
        .iter()
        .filter(|line| line["Message"] == "module started")
        .filter_map(|line| line["EventProperties"]["module"].as_str())
        .collect();
    assert_eq!(started, ["Storage", "Worker", "Api"]);
    assert!(
        parsed
            .iter()
            .any(|line| line["Message"] == "the instance is stopped"),
        "no message about the stopped instance"
    );

    // Контекст запроса: корреляция из заголовка, трассировка родителя и её идентификаторы.
    let request = parsed
        .iter()
        .find(|line| line["Message"] == "request handled" && line["CorrelationId"] == correlation)
        .ok_or("no message about the request with the given correlation")?;
    assert_eq!(request["EventProperties"]["traceId"], trace);
    let span = request["EventProperties"]["spanId"]
        .as_str()
        .ok_or("a span id")?;
    assert!(
        span.len() == 16 && span.chars().all(|character| character.is_ascii_hexdigit()),
        "the span id: {span}"
    );
    assert_eq!(request["EventProperties"]["status"], 200);
    assert!(
        request["EventProperties"]["elapsed_ms"].as_u64().is_some(),
        "the elapsed time: {request}"
    );
    assert_eq!(request["traceId"], trace);
    assert_eq!(request["spanId"], span);
    Ok(())
}

/// Журнал в человекочитаемом формате: метка времени, уровень, колонки и свойства.
#[tokio::test]
async fn journal_writes_human_readable_lines() -> Result<()> {
    let flag = tempfile::NamedTempFile::new()?;
    let worker = format!("  drain: 0s\n  neighbour: {}\n", flag.path().display());
    let mut trial = start_with("  logs:\n    template: human\n", &worker).await?;
    assert_eq!(get(trial.address, "/readyz").await?.status, 200);

    let lines = stop(&mut trial).await?;
    let journal: Vec<&String> = lines
        .iter()
        .filter(|line| !line.starts_with("event: "))
        .collect();
    assert!(!journal.is_empty(), "no journal lines: {lines:?}");
    for line in &journal {
        assert!(
            is_human_line(line),
            "a line in an unexpected format: {line}"
        );
    }

    // Сообщение стоит после колонок уровня и корреляции; свойства дописаны в конце строки.
    let expected = format!("the instance is running service=trial version={VERSION} modules=3");
    let running = journal
        .iter()
        .find(|line| line.get(39..) == Some(expected.as_str()))
        .ok_or_else(|| format!("no message about the running instance: {journal:?}"))?;
    assert_eq!(running.get(25..30), Some("INFO "));
    assert!(
        journal.iter().any(|line| line
            .get(39..)
            .is_some_and(|text| text.starts_with("module started module="))),
        "no message about a started module: {journal:?}"
    );
    assert!(
        journal
            .iter()
            .any(|line| line.get(39..) == Some("the instance is stopped")),
        "no message about the stopped instance: {journal:?}"
    );
    Ok(())
}
