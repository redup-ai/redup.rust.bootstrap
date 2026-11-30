//! Общая обвязка сценариев: запуск эталонной службы и HTTP-клиент.

#![allow(
    dead_code,
    unreachable_pub,
    clippy::expect_used,
    clippy::panic,
    clippy::unwrap_used
)]

use std::net::TcpListener;
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// Результат сценария.
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Предел ожидания запуска службы.
const STARTUP: Duration = Duration::from_secs(30);

/// Очередь запусков: свободные порты переиспользуются, параллельные службы мешают друг другу.
pub fn lock_trial() -> std::fs::File {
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
pub fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("a free port")
        .local_addr()
        .expect("the address")
        .port()
}

/// Запущенная служба.
pub struct Trial {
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
    /// Запустить службу с конфигурацией `config` и дождаться, пока порт `port` начнёт принимать
    /// соединения.
    pub async fn start(config: &str, port: u16) -> Result<Self> {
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
        let trial = Self {
            child,
            _directory: directory,
            _lock: lock,
        };
        if !wait_port(port).await {
            return Err("the trial service did not start".into());
        }
        Ok(trial)
    }
}

/// Ждёт, пока порт начнёт принимать соединения.
pub async fn wait_port(port: u16) -> bool {
    let deadline = tokio::time::Instant::now() + STARTUP;
    while tokio::time::Instant::now() < deadline {
        if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

/// Ждёт, пока служба станет готовой: зависимости поднялись, накат завершён.
pub async fn wait_ready(port: u16) -> bool {
    let deadline = tokio::time::Instant::now() + STARTUP;
    while tokio::time::Instant::now() < deadline {
        if let Ok(response) = get(port, "/readyz").await
            && response.status == 200
        {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

/// Ждёт, пока шлюз MCP опубликует инструменты.
pub async fn wait_tools(port: u16) -> bool {
    wait_tools_with(port, None).await
}

/// То же с токеном: при принудительной аутентификации список без токена не отдаётся.
pub async fn wait_tools_with(port: u16, token: Option<&str>) -> bool {
    let deadline = tokio::time::Instant::now() + STARTUP;
    let body = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
    while tokio::time::Instant::now() < deadline {
        let response = match token {
            Some(token) => post_auth(port, "/mcp", token, body.clone()).await,
            None => post(port, "/mcp", body.clone()).await,
        };
        if let Ok(response) = response
            && response.status == 200
            && let Ok(body) = serde_json::from_str::<Value>(&response.body)
            && body["result"]["tools"]
                .as_array()
                .is_some_and(|tools| !tools.is_empty())
        {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

/// Ответ HTTP: код и тело.
pub struct Response {
    /// Код ответа.
    pub status: u16,
    /// Тело ответа.
    pub body: String,
}

impl Response {
    /// Тело как JSON.
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body)
            .unwrap_or_else(|error| panic!("the body is not JSON ({error}): {}", self.body))
    }
}

/// Выполнить JSON-RPC запрос по HTTP.
pub async fn post(port: u16, path: &str, body: Value) -> Result<Response> {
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

/// Выполнить POST с заголовком авторизации.
pub async fn post_auth(port: u16, path: &str, token: &str, body: Value) -> Result<Response> {
    let body = body.to_string();
    let request = format!(
        "POST {path} HTTP/1.1\r\n\
         Host: 127.0.0.1:{port}\r\n\
         Content-Type: application/json\r\n\
         Accept: application/json, text/event-stream\r\n\
         MCP-Protocol-Version: 2025-06-18\r\n\
         Authorization: Bearer {token}\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\
         \r\n\
         {body}",
        body.len()
    );
    exchange(port, request).await
}

/// Выполнить GET-запрос.
pub async fn get(port: u16, path: &str) -> Result<Response> {
    let request = format!(
        "GET {path} HTTP/1.1\r\n\
         Host: 127.0.0.1:{port}\r\n\
         Connection: close\r\n\
         \r\n"
    );
    exchange(port, request).await
}

/// Отправить запрос и разобрать ответ.
pub async fn exchange(port: u16, request: String) -> Result<Response> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await?;
    stream.write_all(request.as_bytes()).await?;
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await?;
    parse(&bytes)
}

/// Разобрать ответ HTTP/1.1.
pub fn parse(bytes: &[u8]) -> Result<Response> {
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
pub fn unchunk(mut body: &str) -> Result<String> {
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
pub fn initialize() -> Value {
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
pub async fn tools(port: u16, path: &str) -> Result<Vec<String>> {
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
pub async fn call(port: u16, name: &str, arguments: Value) -> Result<Value> {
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
pub fn text(result: &Value) -> &str {
    result["result"]["content"][0]["text"]
        .as_str()
        .expect("the result text")
}
