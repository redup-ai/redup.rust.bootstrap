//! Сценарии с настоящим процессом эталонной службы: сигналы, пробы и порядок остановки.

#![cfg(unix)]

use std::net::SocketAddr;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Настройки обработчика по умолчанию: дренаж мгновенный.
const WORKER: &str = "  drain: 0s\n";

const STARTUP: Duration = Duration::from_secs(20);

/// Запущенная служба: процесс, строки её стандартного вывода и адрес слушателя.
struct Trial {
    child: tokio::process::Child,
    output: tokio::sync::mpsc::UnboundedReceiver<String>,
    address: SocketAddr,
    _directory: tempfile::TempDir,
}

impl Trial {
    /// Останавливает служебный процесс, если тест окончен раньше.
    fn abort(&mut self) {
        let _ = self.child.start_kill();
    }
}

/// Запускает службу с настройками `worker` и ждёт, пока она начнёт отвечать на пробу.
async fn start(worker: &str) -> Result<Trial> {
    let directory = tempfile::tempdir()?;
    let probe = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = probe.local_addr()?.port();
    drop(probe);
    let config = format!(
        "bootstrap:\n  rest:\n    host: 127.0.0.1\n    port: {port}\nworkerSettings:\n{worker}"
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

/// Ответ на GET по пути `path`.
async fn get(address: SocketAddr, path: &str) -> Result<Reply> {
    let mut stream = tokio::net::TcpStream::connect(address).await?;
    let request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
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
    Ok(Reply {
        status,
        body: body.to_owned(),
    })
}

/// Код и тело ответа.
struct Reply {
    status: u16,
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
