//! Сценарии шлюза MCP с настоящим процессом эталонной службы: список, вызов, ошибки, группы,
//! общий порт с REST и метрики.

#![cfg(unix)]
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

mod common;

use std::time::Duration;

use common::{Result, Trial, call, free_port, get, initialize, post, text, tools, wait_tools};
use serde_json::json;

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
    assert!(wait_tools(mcp).await);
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
    let trial = Trial::start(&config(grpc, mcp, ""), mcp).await?;
    assert!(wait_tools(mcp).await);
    assert_eq!(post(mcp, "/mcp/trial", initialize()).await?.status, 200);
    assert_eq!(post(mcp, "/mcp/unknown", initialize()).await?.status, 404);
    assert_eq!(
        post(mcp, "/mcp/trial/extra", initialize()).await?.status,
        404
    );
    drop(trial);

    let grpc = free_port();
    let mcp = free_port();
    let _trial = Trial::start(&config(grpc, mcp, "  allowMutations: true\n"), mcp).await?;
    assert!(wait_tools(mcp).await);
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
    assert!(wait_tools(mcp).await);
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
    assert!(wait_tools(port).await);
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
