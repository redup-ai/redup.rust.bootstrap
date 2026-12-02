//! Сквозные сценарии транскодинга: REST-маршруты поверх того же gRPC-конвейера.

#![cfg(unix)]
#![allow(clippy::expect_used)]

use std::net::SocketAddr;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const STARTUP: Duration = Duration::from_secs(20);
const WORKER: &str = "  drain: 0s\n";

/// Ответ HTTP: код, тип содержимого и тело.
struct Reply {
    status: u16,
    content_type: String,
    content_encoding: String,
    content_length: Option<usize>,
    body: Vec<u8>,
}

impl Reply {
    /// Тело после распаковки gzip; без сжатия — как есть.
    fn decoded(&self) -> Result<Vec<u8>> {
        if self.content_encoding.eq_ignore_ascii_case("gzip") {
            use std::io::Read as _;
            let mut decoder = flate2::read::GzDecoder::new(self.body.as_slice());
            let mut decoded = Vec::new();
            decoder.read_to_end(&mut decoded)?;
            Ok(decoded)
        } else {
            Ok(self.body.clone())
        }
    }

    /// Тело как текст для сообщений об ошибке.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// Очередь запусков: свободные порты переиспользуются, параллельные службы мешают друг другу.
static SERIAL: std::sync::OnceLock<std::sync::Arc<tokio::sync::Mutex<()>>> =
    std::sync::OnceLock::new();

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

/// Запущенная служба.
struct Trial {
    child: tokio::process::Child,
    _directory: tempfile::TempDir,
    _guard: tokio::sync::OwnedMutexGuard<()>,
    _lock: std::fs::File,
}

impl Trial {
    fn abort(&mut self) {
        let _ = self.child.start_kill();
    }
}

/// Свободный порт на loopback.
fn free_port() -> Result<u16> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?.port())
}

/// Запускает службу с секциями `bootstrap` (отступ — два пробела).
async fn start(bootstrap: &str, probe: SocketAddr) -> Result<Trial> {
    let guard = std::sync::Arc::clone(
        SERIAL.get_or_init(|| std::sync::Arc::new(tokio::sync::Mutex::new(()))),
    )
    .lock_owned()
    .await;
    let lock = lock_trial();
    let directory = tempfile::tempdir()?;
    let config = format!("bootstrap:\n{bootstrap}workerSettings:\n{WORKER}");
    std::fs::write(directory.path().join("config.yaml"), config)?;
    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_trial"))
        .env("TRIAL_CONFIG", directory.path())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let stdout = child.stdout.take().ok_or("the output is not captured")?;
    tokio::spawn(async move {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(_)) = lines.next_line().await {}
    });
    let deadline = tokio::time::Instant::now() + STARTUP;
    loop {
        if let Ok(reply) = request(probe, "GET", "/livez", &[], &[]).await
            && reply.status == 200
        {
            return Ok(Trial {
                child,
                _directory: directory,
                _guard: guard,
                _lock: lock,
            });
        }
        if tokio::time::Instant::now() > deadline {
            let _ = child.start_kill();
            return Err("the service did not start in time".into());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Выполняет HTTP-запрос по соединению с `Connection: close`.
async fn request(
    address: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Result<Reply> {
    let mut stream = tokio::net::TcpStream::connect(address).await?;
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes()).await?;
    stream.write_all(body).await?;
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await?;
    let split = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or("no header end in the response")?;
    let head = std::str::from_utf8(&response[..split])?;
    let body = &response[split + 4..];
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .ok_or("no status line in the response")?
        .parse()?;
    let header = |name: &str| {
        head.lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(header, _)| header.eq_ignore_ascii_case(name))
            .map_or_else(String::new, |(_, value)| value.trim().to_owned())
    };
    let content_type = header("content-type");
    let content_encoding = header("content-encoding");
    let content_length = header("content-length").parse().ok();
    Ok(Reply {
        status,
        content_type,
        content_encoding,
        content_length,
        body: body.to_vec(),
    })
}

/// Секции REST и gRPC; порт транскодинга — `transcoding`.
fn bootstrap(rest: u16, grpc: u16, transcoding: u16) -> String {
    format!(
        "  rest:\n    host: 127.0.0.1\n    port: {rest}\n  grpc:\n    host: 127.0.0.1\n    port: {grpc}\n    transcoding:\n      port: {transcoding}\n"
    )
}

#[tokio::test]
async fn separate_transcoding_port_serves_rest() -> Result<()> {
    let rest = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let grpc = free_port()?;
    let transcoding = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let mut trial = start(&bootstrap(rest.port(), grpc, transcoding.port()), rest).await?;

    let reply = request(
        transcoding,
        "POST",
        "/v1/trial/uni",
        &[("content-type", "application/json")],
        br#"{"delayMs":0,"payload":"AQI="}"#,
    )
    .await?;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert!(reply.content_type.starts_with("application/json"));
    let value: serde_json::Value = serde_json::from_slice(&reply.body)?;
    assert_eq!(value["payload"], "AQI=");
    assert_eq!(value["delayMs"], 0);

    // Инфраструктурные пути остаются на своём порту.
    let reply = request(rest, "GET", "/livez", &[], &[]).await?;
    assert_eq!(reply.status, 200);
    trial.abort();
    Ok(())
}

#[tokio::test]
async fn transcoded_routes_also_answer_on_the_rest_port() -> Result<()> {
    let rest = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let grpc = free_port()?;
    let transcoding = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let mut trial = start(&bootstrap(rest.port(), grpc, transcoding.port()), rest).await?;

    let reply = request(rest, "GET", "/v1/trial/7", &[], &[]).await?;
    assert_eq!(reply.status, 200, "{}", reply.text());
    // На порту REST раскрытие тоже безопасное: внутренние детали не уходят.
    let reply = request(
        rest,
        "POST",
        "/v1/trial/fail",
        &[("content-type", "application/json")],
        br#"{"failInternal":true}"#,
    )
    .await?;
    assert_eq!(reply.status, 500);
    let value: serde_json::Value = serde_json::from_slice(&reply.body)?;
    assert!(value.get("details").is_none());
    let message = value["message"].as_str().ok_or("no message")?;
    assert!(message.starts_with("Internal error. Reference: "));
    trial.abort();
    Ok(())
}

#[tokio::test]
async fn shared_port_serves_both_surfaces() -> Result<()> {
    let rest = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let grpc = free_port()?;
    let mut trial = start(&bootstrap(rest.port(), grpc, rest.port()), rest).await?;

    let probe = request(rest, "GET", "/livez", &[], &[]).await?;
    assert_eq!(probe.status, 200);
    let reply = request(
        rest,
        "POST",
        "/v1/trial/uni",
        &[("content-type", "application/json")],
        br#"{"payload":"aGk="}"#,
    )
    .await?;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let value: serde_json::Value = serde_json::from_slice(&reply.body)?;
    assert_eq!(value["payload"], "aGk=");
    trial.abort();
    Ok(())
}

#[tokio::test]
async fn transcoded_body_above_thirty_mebibytes_is_accepted() -> Result<()> {
    let rest = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let grpc = free_port()?;
    let transcoding = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let mut trial = start(&bootstrap(rest.port(), grpc, transcoding.port()), rest).await?;

    // 24 МиБ нулей дают base64 длиной 32 МиБ — заведомо больше 30 МиБ.
    let payload = "A".repeat(32 * 1024 * 1024);
    let body = format!("{{\"payload\":\"{payload}\"}}");
    let reply = request(
        transcoding,
        "POST",
        "/v1/trial/uni",
        &[("content-type", "application/json")],
        body.as_bytes(),
    )
    .await?;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let value: serde_json::Value = serde_json::from_slice(&reply.decoded()?)?;
    assert_eq!(value["payload"].as_str().map(str::len), Some(payload.len()));
    trial.abort();
    Ok(())
}

#[tokio::test]
async fn path_parameter_and_defaults_are_rendered() -> Result<()> {
    let rest = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let grpc = free_port()?;
    let transcoding = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let mut trial = start(&bootstrap(rest.port(), grpc, transcoding.port()), rest).await?;

    let reply = request(transcoding, "GET", "/v1/trial/7", &[], &[]).await?;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let value: serde_json::Value = serde_json::from_slice(&reply.body)?;
    assert_eq!(value["delayMs"], 7);
    assert_eq!(value["payload"], "");
    assert_eq!(value["failPublic"], false);
    assert_eq!(value["failInternal"], false);
    trial.abort();
    Ok(())
}

#[tokio::test]
async fn public_error_keeps_reason_and_internal_is_hidden() -> Result<()> {
    let rest = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let grpc = free_port()?;
    let transcoding = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let mut trial = start(&bootstrap(rest.port(), grpc, transcoding.port()), rest).await?;

    let reply = request(
        transcoding,
        "POST",
        "/v1/trial/fail",
        &[("content-type", "application/json")],
        br#"{"failPublic":true}"#,
    )
    .await?;
    assert_eq!(reply.status, 404, "{}", reply.text());
    let value: serde_json::Value = serde_json::from_slice(&reply.body)?;
    assert_eq!(value["code"], 5);
    assert_eq!(value["status"], "NOT_FOUND");
    assert_eq!(value["message"], "the trial item is missing");
    assert_eq!(value["reason"], "TRIAL_MISSING");

    let reply = request(
        transcoding,
        "POST",
        "/v1/trial/fail",
        &[("content-type", "application/json")],
        br#"{"failInternal":true}"#,
    )
    .await?;
    assert_eq!(reply.status, 500);
    let value: serde_json::Value = serde_json::from_slice(&reply.body)?;
    assert_eq!(value["code"], 13);
    assert_eq!(value["status"], "INTERNAL");
    let message = value["message"].as_str().ok_or("no message")?;
    assert!(
        message.starts_with("Internal error. Reference: "),
        "{message}"
    );
    assert!(value.get("reason").is_none());
    trial.abort();
    Ok(())
}

#[tokio::test]
async fn short_json_is_not_compressed_and_has_exact_length() -> Result<()> {
    let rest = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let grpc = free_port()?;
    let transcoding = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let mut trial = start(&bootstrap(rest.port(), grpc, transcoding.port()), rest).await?;

    let reply = request(
        transcoding,
        "POST",
        "/v1/trial/uni",
        &[
            ("content-type", "application/json"),
            ("accept-encoding", "gzip"),
        ],
        br#"{"payload":"AQI="}"#,
    )
    .await?;
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.content_encoding, "");
    assert_eq!(reply.content_length, Some(reply.body.len()));
    trial.abort();
    Ok(())
}

#[tokio::test]
async fn long_metrics_are_compressed() -> Result<()> {
    let rest = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let grpc = free_port()?;
    let transcoding = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let mut trial = start(&bootstrap(rest.port(), grpc, transcoding.port()), rest).await?;

    let reply = request(rest, "GET", "/metrics", &[("accept-encoding", "gzip")], &[]).await?;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.content_encoding, "gzip");
    let decoded = String::from_utf8(reply.decoded()?)?;
    assert!(
        decoded.contains("# TYPE"),
        "the metrics text is not returned"
    );
    trial.abort();
    Ok(())
}

#[tokio::test]
async fn enum_prefix_is_stripped_and_full_name_is_accepted() -> Result<()> {
    let rest = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let grpc = free_port()?;
    let transcoding = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let mut trial = start(&bootstrap(rest.port(), grpc, transcoding.port()), rest).await?;

    for color in ["DARK_RED", "COLOR_DARK_RED"] {
        let body = format!(r#"{{"color":"{color}"}}"#);
        let reply = request(
            transcoding,
            "POST",
            "/v1/trial/uni",
            &[("content-type", "application/json")],
            body.as_bytes(),
        )
        .await?;
        assert_eq!(reply.status, 200, "{}", reply.text());
        let value: serde_json::Value = serde_json::from_slice(&reply.body)?;
        assert_eq!(value["color"], "DARK_RED");
    }
    trial.abort();
    Ok(())
}

#[tokio::test]
async fn enum_prefix_can_be_kept() -> Result<()> {
    let rest = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let grpc = free_port()?;
    let transcoding = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let bootstrap = format!(
        "  rest:\n    host: 127.0.0.1\n    port: {}\n  grpc:\n    host: 127.0.0.1\n    port: {grpc}\n    transcoding:\n      port: {}\n      removeEnumPrefix: false\n",
        rest.port(),
        transcoding.port()
    );
    let mut trial = start(&bootstrap, rest).await?;

    let reply = request(
        transcoding,
        "POST",
        "/v1/trial/uni",
        &[("content-type", "application/json")],
        br#"{"color":"DARK_RED"}"#,
    )
    .await?;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let value: serde_json::Value = serde_json::from_slice(&reply.body)?;
    assert_eq!(value["color"], "COLOR_DARK_RED");
    trial.abort();
    Ok(())
}

#[tokio::test]
async fn query_parameters_fill_the_request() -> Result<()> {
    let rest = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let grpc = free_port()?;
    let transcoding = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let mut trial = start(&bootstrap(rest.port(), grpc, transcoding.port()), rest).await?;

    let reply = request(
        transcoding,
        "GET",
        "/v1/trial/query?delayMs=6&payload=AQI=",
        &[],
        &[],
    )
    .await?;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let value: serde_json::Value = serde_json::from_slice(&reply.body)?;
    assert_eq!(value["delayMs"], 6);
    assert_eq!(value["payload"], "AQI=");
    trial.abort();
    Ok(())
}

#[tokio::test]
async fn full_exposure_returns_status_with_details() -> Result<()> {
    let rest = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let grpc = free_port()?;
    let transcoding = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let bootstrap = format!(
        "  rest:\n    host: 127.0.0.1\n    port: {}\n  grpc:\n    host: 127.0.0.1\n    port: {grpc}\n    transcoding:\n      port: {}\n      errorExposure: full\n",
        rest.port(),
        transcoding.port()
    );
    let mut trial = start(&bootstrap, rest).await?;

    let reply = request(
        transcoding,
        "POST",
        "/v1/trial/fail",
        &[("content-type", "application/json")],
        br#"{"failInternal":true}"#,
    )
    .await?;
    assert_eq!(reply.status, 500);
    let value: serde_json::Value = serde_json::from_slice(&reply.body)?;
    assert_eq!(value["code"], 13);
    assert_eq!(value["message"], "the trial source is broken");
    assert!(value["details"].is_array(), "{}", reply.text());
    trial.abort();
    Ok(())
}

#[tokio::test]
async fn method_and_validation_errors_are_flat() -> Result<()> {
    let rest = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let grpc = free_port()?;
    let transcoding = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let mut trial = start(&bootstrap(rest.port(), grpc, transcoding.port()), rest).await?;

    let reply = request(transcoding, "PUT", "/v1/trial/uni", &[], &[]).await?;
    assert_eq!(reply.status, 405);
    let value: serde_json::Value = serde_json::from_slice(&reply.body)?;
    assert_eq!(value["status"], "UNIMPLEMENTED");

    let reply = request(
        transcoding,
        "POST",
        "/v1/trial/uni",
        &[("content-type", "application/json")],
        br#"{"delayMs":"many"}"#,
    )
    .await?;
    assert_eq!(reply.status, 400);
    let value: serde_json::Value = serde_json::from_slice(&reply.body)?;
    assert_eq!(value["code"], 3);
    assert_eq!(value["status"], "INVALID_ARGUMENT");
    trial.abort();
    Ok(())
}

#[tokio::test]
async fn negative_compression_threshold_is_rejected() -> Result<()> {
    let _guard = std::sync::Arc::clone(
        SERIAL.get_or_init(|| std::sync::Arc::new(tokio::sync::Mutex::new(()))),
    )
    .lock_owned()
    .await;
    let _lock = lock_trial();
    let directory = tempfile::tempdir()?;
    let rest = free_port()?;
    let grpc = free_port()?;
    let transcoding = free_port()?;
    let config = format!(
        "bootstrap:\n  rest:\n    host: 127.0.0.1\n    port: {rest}\n    compressionThreshold: -1\n  grpc:\n    host: 127.0.0.1\n    port: {grpc}\n    transcoding:\n      port: {transcoding}\nworkerSettings:\n  drain: 0s\n"
    );
    std::fs::write(directory.path().join("config.yaml"), config)?;
    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_trial"))
        .env("TRIAL_CONFIG", directory.path())
        .stdout(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let status = tokio::time::timeout(Duration::from_secs(10), child.wait()).await??;
    assert!(!status.success());
    Ok(())
}

#[tokio::test]
async fn shared_port_requires_equal_hosts() -> Result<()> {
    let _guard = std::sync::Arc::clone(
        SERIAL.get_or_init(|| std::sync::Arc::new(tokio::sync::Mutex::new(()))),
    )
    .lock_owned()
    .await;
    let _lock = lock_trial();
    let directory = tempfile::tempdir()?;
    let rest = free_port()?;
    let grpc = free_port()?;
    let config = format!(
        "bootstrap:\n  rest:\n    host: 127.0.0.1\n    port: {rest}\n  grpc:\n    host: 0.0.0.0\n    port: {grpc}\n    transcoding:\n      port: {rest}\nworkerSettings:\n  drain: 0s\n"
    );
    std::fs::write(directory.path().join("config.yaml"), config)?;
    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_trial"))
        .env("TRIAL_CONFIG", directory.path())
        .stdout(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let status = tokio::time::timeout(Duration::from_secs(10), child.wait()).await??;
    assert!(!status.success());
    Ok(())
}

#[tokio::test]
async fn openapi_document_is_served() -> Result<()> {
    let rest = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let grpc = free_port()?;
    let transcoding = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let mut trial = start(&bootstrap(rest.port(), grpc, transcoding.port()), rest).await?;

    let reply = request(transcoding, "GET", "/openapi/trial.v1.json", &[], &[]).await?;
    assert_eq!(reply.status, 200, "{}", reply.text());
    let value: serde_json::Value = serde_json::from_slice(&reply.body)?;
    assert_eq!(value["openapi"], "3.1.0");
    assert!(value["paths"]["/v1/trial/uni"]["post"].is_object());
    assert!(value["components"]["schemas"]["trial.v1.TrialMessage"].is_object());
    assert_eq!(
        value["paths"]["/v1/trial/echo/blob"]["post"]["requestBody"]["content"]["application/json"]
            ["schema"]["$ref"],
        "#/components/schemas/trial.v1.EchoBlobRequest"
    );
    assert!(
        value["components"]["schemas"]["trial.v1.EchoBlobRequest"].is_object(),
        "the request body schema is not registered"
    );
    trial.abort();
    Ok(())
}

#[tokio::test]
async fn openapi_can_be_disabled() -> Result<()> {
    let rest = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let grpc = free_port()?;
    let transcoding = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let bootstrap = format!(
        "  rest:\n    host: 127.0.0.1\n    port: {}\n  grpc:\n    host: 127.0.0.1\n    port: {grpc}\n    transcoding:\n      port: {}\n      enableOpenApi: false\n",
        rest.port(),
        transcoding.port()
    );
    let mut trial = start(&bootstrap, rest).await?;
    let reply = request(transcoding, "GET", "/openapi/trial.v1.json", &[], &[]).await?;
    assert_eq!(reply.status, 404);
    trial.abort();
    Ok(())
}

#[tokio::test]
async fn zero_threshold_compresses_short_json() -> Result<()> {
    let rest = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let grpc = free_port()?;
    let transcoding = SocketAddr::from(([127, 0, 0, 1], free_port()?));
    let bootstrap = format!(
        "  rest:\n    host: 127.0.0.1\n    port: {}\n    compressionThreshold: 0\n  grpc:\n    host: 127.0.0.1\n    port: {grpc}\n    transcoding:\n      port: {}\n",
        rest.port(),
        transcoding.port()
    );
    let mut trial = start(&bootstrap, rest).await?;

    let reply = request(
        transcoding,
        "POST",
        "/v1/trial/uni",
        &[
            ("content-type", "application/json"),
            ("accept-encoding", "gzip"),
        ],
        br#"{"payload":"AQI="}"#,
    )
    .await?;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.content_encoding, "gzip");
    let value: serde_json::Value = serde_json::from_slice(&reply.decoded()?)?;
    assert_eq!(value["payload"], "AQI=");
    trial.abort();
    Ok(())
}
