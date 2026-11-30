//! Сценарии шлюза MCP с настоящим процессом эталонной службы: список, вызов, ошибки, группы,
//! общий порт с REST и метрики.

#![cfg(unix)]
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::net::TcpListener;
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Предел ожидания запуска службы.
const STARTUP: Duration = Duration::from_secs(30);

/// Очередь запусков: свободные порты переиспользуются, параллельные службы мешают друг другу.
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

/// Свободный порт локального хоста.
fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("a free port")
        .local_addr()
        .expect("the address")
        .port()
}

/// Запущенная служба.
struct Trial {
    child: tokio::process::Child,
    _directory: tempfile::TempDir,
    _lock: std::fs::File,
}

impl Drop for Trial {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
    }
}

impl Trial {
    /// Запустить службу с конфигурацией `config`.
    async fn start(config: &str, mcp: u16) -> Result<Self> {
        let lock = lock_trial();
        let directory = tempfile::tempdir()?;
        std::fs::write(directory.path().join("config.yaml"), config)?;
        let child = tokio::process::Command::new(env!("CARGO_BIN_EXE_trial"))
            .env("TRIAL_CONFIG", directory.path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let mut trial = Self {
            child,
            _directory: directory,
            _lock: lock,
        };
        if !wait_ready(mcp).await {
            let _ = trial.child.start_kill();
            return Err("the MCP gate did not start".into());
        }
        Ok(trial)
    }
}

/// Ждёт, пока порт начнёт принимать соединения.
async fn wait_ready(port: u16) -> bool {
    let deadline = tokio::time::Instant::now() + STARTUP;
    while tokio::time::Instant::now() < deadline {
        if TcpStream::connect(("127.0.0.1", port)).await.is_ok()
            && let Ok(names) = tools(port, "/mcp").await
            && !names.is_empty()
        {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

/// Ответ HTTP: код и тело.
struct Response {
    status: u16,
    body: String,
}

impl Response {
    /// Тело как JSON.
    fn json(&self) -> Value {
        serde_json::from_str(&self.body)
            .unwrap_or_else(|error| panic!("the body is not JSON ({error}): {}", self.body))
    }
}

/// Выполнить JSON-RPC запрос по HTTP.
async fn post(port: u16, path: &str, body: Value) -> Result<Response> {
    let body = body.to_string();
    let request = format!(
        "POST {path} HTTP/1.1\r\n\
         Host: 127.0.0.1:{port}\r\n\
         Content-Type: application/json\r\n\
         Accept: application/json, text/event-stream\r\n\
         MCP-Protocol-Version: 2025-06-18\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\
         \r\n\
         {body}",
        body.len()
    );
    exchange(port, request).await
}

/// Выполнить GET-запрос.
async fn get(port: u16, path: &str) -> Result<Response> {
    let request = format!(
        "GET {path} HTTP/1.1\r\n\
         Host: 127.0.0.1:{port}\r\n\
         Connection: close\r\n\
         \r\n"
    );
    exchange(port, request).await
}

/// Отправить запрос и разобрать ответ.
async fn exchange(port: u16, request: String) -> Result<Response> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await?;
    stream.write_all(request.as_bytes()).await?;
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await?;
    parse(&bytes)
}

/// Разобрать ответ HTTP/1.1.
fn parse(bytes: &[u8]) -> Result<Response> {
    let text = String::from_utf8_lossy(bytes);
    let (head, body) = text
        .split_once("\r\n\r\n")
        .ok_or("the response has no header boundary")?;
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .ok_or("the response has no status")?;
    let chunked = lines.any(|line| {
        line.to_ascii_lowercase()
            .starts_with("transfer-encoding: chunked")
    });
    let body = if chunked {
        unchunk(body)?
    } else {
        body.to_owned()
    };
    Ok(Response { status, body })
}

/// Раскодировать тело в кусках.
fn unchunk(mut body: &str) -> Result<String> {
    let mut result = String::new();
    loop {
        let (size, rest) = body
            .split_once("\r\n")
            .ok_or("the chunk has no size line")?;
        let size = usize::from_str_radix(size.trim(), 16)?;
        if size == 0 {
            return Ok(result);
        }
        if rest.len() < size + 2 {
            return Err("the chunk is truncated".into());
        }
        result.push_str(&rest[..size]);
        body = &rest[size + 2..];
    }
}

/// JSON-RPC запрос инициализации.
fn initialize() -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "trial-test", "version": "1"},
        },
    })
}

/// Список инструментов.
async fn tools(port: u16, path: &str) -> Result<Vec<String>> {
    let response = post(
        port,
        path,
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    )
    .await?;
    let body = response.json();
    Ok(body["result"]["tools"]
        .as_array()
        .expect("the tools list")
        .iter()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect())
}

/// Вызов инструмента.
async fn call(port: u16, name: &str, arguments: Value) -> Result<Value> {
    let response = post(
        port,
        "/mcp",
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {"name": name, "arguments": arguments},
        }),
    )
    .await?;
    Ok(response.json())
}

/// Текст результата инструмента.
fn text(result: &Value) -> &str {
    result["result"]["content"][0]["text"]
        .as_str()
        .expect("the result text")
}

/// Конфигурация без REST: только gRPC и MCP.
fn config(grpc: u16, mcp: u16, extra: &str) -> String {
    format!(
        "bootstrap:\n\
         \x20 rest: ~\n\
         \x20 grpc:\n\
         \x20   host: 127.0.0.1\n\
         \x20   port: {grpc}\n\
         \x20   transcoding: ~\n\
         mcp:\n\
         \x20 host: 127.0.0.1\n\
         \x20 port: {mcp}\n{extra}"
    )
}

#[tokio::test]
async fn tools_are_listed_and_called_with_safe_errors() -> Result<()> {
    let grpc = free_port();
    let mcp = free_port();
    let _trial = Trial::start(&config(grpc, mcp, ""), mcp).await?;
    let _ = post(mcp, "/mcp", initialize()).await?;
    let names = tools(mcp, "/mcp").await?;
    assert!(names.contains(&"echo".to_owned()));
    assert!(names.contains(&"probe_hash".to_owned()));
    assert!(names.contains(&"echo_blob".to_owned()));
    assert!(!names.contains(&"fail".to_owned()));
    assert!(!names.contains(&"proxy".to_owned()));

    let schema = post(
        mcp,
        "/mcp",
        json!({"jsonrpc": "2.0", "id": 4, "method": "tools/list"}),
    )
    .await?
    .json();
    let tools = schema["result"]["tools"].as_array().expect("tools");
    let blob = tools
        .iter()
        .find(|tool| tool["name"] == "echo_blob")
        .expect("the echo_blob tool");
    let blob = &blob["inputSchema"]["properties"]["request"]["properties"]["blob"]["properties"];
    assert_eq!(blob["hash"]["type"], "string");
    assert!(
        blob["hash"]["pattern"]
            .as_str()
            .is_some_and(|pattern| pattern.contains("0-9a-fA-F"))
    );
    assert_eq!(blob["parts"]["items"]["type"], "string");
    assert_eq!(blob["size"]["type"], "integer");
    let parent = blob["parent"]["type"]
        .as_array()
        .expect("the nullable hash type");
    assert!(parent.iter().any(|value| value == "string"));
    assert!(parent.iter().any(|value| value == "null"));

    let ok = call(mcp, "probe_hash", json!({"value": "0xABC"})).await?;
    assert_eq!(ok["result"]["isError"], false);
    assert!(text(&ok).contains("00000000000000000000000000000abc"));

    let bad = call(mcp, "probe_hash", json!({"value": "not-a-hash"})).await?;
    assert_eq!(bad["result"]["isError"], true);
    assert!(text(&bad).contains("value"));
    assert!(!text(&bad).contains("Correlation id"));

    let public = call(
        mcp,
        "echo",
        json!({
            "payload": "",
            "delay_ms": 0,
            "fail_public": true,
            "fail_internal": false,
            "color": "COLOR_BLUE",
        }),
    )
    .await?;
    assert_eq!(public["result"]["isError"], true);
    assert!(text(&public).contains("the trial item is missing [TRIAL_MISSING]"));

    let internal = call(
        mcp,
        "echo",
        json!({
            "payload": "",
            "delay_ms": 0,
            "fail_public": false,
            "fail_internal": true,
            "color": "COLOR_UNSPECIFIED",
        }),
    )
    .await?;
    assert_eq!(internal["result"]["isError"], true);
    assert!(text(&internal).contains("Internal error. Correlation id:"));
    assert!(!text(&internal).contains("the trial source is broken"));
    Ok(())
}

#[tokio::test]
async fn groups_and_mutations_follow_the_configuration() -> Result<()> {
    let grpc = free_port();
    let mcp = free_port();
    let _trial = Trial::start(&config(grpc, mcp, ""), mcp).await?;
    assert_eq!(post(mcp, "/mcp/trial", initialize()).await?.status, 200);
    assert_eq!(post(mcp, "/mcp/unknown", initialize()).await?.status, 404);
    assert_eq!(
        post(mcp, "/mcp/trial/extra", initialize()).await?.status,
        404
    );
    let _ = _trial;
    drop(_trial);

    let grpc = free_port();
    let mcp = free_port();
    let _trial = Trial::start(&config(grpc, mcp, "  allowMutations: true\n"), mcp).await?;
    let names = tools(mcp, "/mcp").await?;
    assert!(names.contains(&"fail".to_owned()));
    assert!(names.contains(&"proxy".to_owned()));
    Ok(())
}

#[tokio::test]
async fn call_timeout_cancels_the_tool() -> Result<()> {
    let grpc = free_port();
    let mcp = free_port();
    let _trial = Trial::start(&config(grpc, mcp, "  callTimeout: 200ms\n"), mcp).await?;
    let started = tokio::time::Instant::now();
    let result = call(
        mcp,
        "echo",
        json!({
            "payload": "",
            "delay_ms": 1000,
            "fail_public": false,
            "fail_internal": false,
            "color": "COLOR_UNSPECIFIED",
        }),
    )
    .await?;
    assert_eq!(result["result"]["isError"], true, "{result}");
    assert_eq!(text(&result), "The call is cancelled.");
    assert!(started.elapsed() < Duration::from_secs(2));
    Ok(())
}

#[tokio::test]
async fn shared_rest_port_serves_both_surfaces_and_metrics() -> Result<()> {
    let grpc = free_port();
    let port = free_port();
    let config = format!(
        "bootstrap:\n\
         \x20 rest:\n\
         \x20   host: 127.0.0.1\n\
         \x20   port: {port}\n\
         \x20 grpc:\n\
         \x20   host: 127.0.0.1\n\
         \x20   port: {grpc}\n\
         \x20   transcoding: ~\n\
         mcp:\n\
         \x20 host: 127.0.0.1\n\
         \x20 port: {port}\n"
    );
    let _trial = Trial::start(&config, port).await?;
    let ready = get(port, "/readyz").await?.status;
    assert_eq!(ready, 200);
    let ok = call(port, "probe_hash", json!({"value": "ff"})).await?;
    assert_eq!(ok["result"]["isError"], false);
    let response = post(port, "/mcp/unknown", initialize()).await?;
    assert_eq!(response.status, 404);
    let metrics = get(port, "/metrics").await?;
    assert_eq!(metrics.status, 200);
    assert!(metrics.body.contains("trial_mcp_tool_calls_total"));
    Ok(())
}
