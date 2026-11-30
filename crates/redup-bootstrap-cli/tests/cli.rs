#![allow(clippy::expect_used, clippy::unwrap_used)]

//! Проверки командной строки `bt` и режима MCP настоящим процессом.

use std::io::Write as _;
use std::process::{Command, Stdio};

/// Выполнить `bt` с аргументами и вернуть код, вывод и ошибки.
fn run(arguments: &[&str]) -> (i32, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_bt"))
        .args(arguments)
        .output()
        .expect("bt starts");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn help_lists_commands_and_returns_success() {
    let (code, stdout, _stderr) = run(&["--help"]);
    assert_eq!(code, 0);
    assert!(stdout.contains("ping"));
    assert!(stdout.contains("change-logging"));
    assert!(stdout.contains("mcp"));
}

#[test]
fn version_command_prints_name_and_version() {
    let (code, stdout, _stderr) = run(&["version"]);
    assert_eq!(code, 0);
    assert!(stdout.starts_with("bt "));
    assert!(stdout.contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn unknown_command_returns_one() {
    let (code, _stdout, stderr) = run(&["unknown"]);
    assert_eq!(code, 1);
    assert!(stderr.contains("unrecognized subcommand"));
}

#[test]
fn invalid_value_returns_two() {
    let (code, _stdout, _stderr) = run(&["ping", "--count", "many"]);
    assert_eq!(code, 2);
}

/// Запустить сервер MCP и обменяться сообщениями.
fn mcp(messages: &[&str]) -> Vec<serde_json::Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_bt"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("bt mcp starts");
    {
        let stdin = child.stdin.as_mut().expect("stdin is piped");
        for message in messages {
            writeln!(stdin, "{message}").expect("message is written");
        }
    }
    let output = child.wait_with_output().expect("bt mcp finishes");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

#[test]
fn mcp_lists_visible_tools_only() {
    let responses = mcp(&[
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
    ]);
    let tools = responses
        .iter()
        .find(|response| response["id"] == 2)
        .and_then(|response| response["result"]["tools"].as_array())
        .expect("tools list is returned");
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert_eq!(tools.len(), 10);
    assert!(names.contains(&"ping"));
    assert!(names.contains(&"dump"));
    assert!(!names.contains(&"watch"));
    assert!(!names.contains(&"halt"));
    assert!(!names.contains(&"consume-logs"));
    assert!(!names.contains(&"traffic"));
    assert!(!names.contains(&"mcp"));
}

#[test]
fn mcp_unknown_tool_is_an_error_result() {
    let responses = mcp(&[
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"nope","arguments":{}}}"#,
    ]);
    let response = responses
        .iter()
        .find(|response| response["id"] == 2)
        .expect("call response is returned");
    assert_eq!(response["result"]["isError"], true);
    assert!(
        response["result"]["content"][0]["text"]
            .as_str()
            .is_some_and(|text| text.contains("Unknown tool"))
    );
}
