//! Сценарии аутентификации: поверхности, анонимные и опциональные методы, step-up, MCP и метрики.

#![cfg(unix)]
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

mod common;

use std::time::{SystemTime, UNIX_EPOCH};

use common::{
    Result, Trial, free_port, get, initialize, post, post_auth, text, wait_tools, wait_tools_with,
};
use redup_bootstrap_auth::testing::TestIssuer;
use serde_json::{Value, json};
use tonic::transport::Channel;
use trial::contract::generated::trial_client::TrialClient;
use trial::contract::generated::{
    ProbeHashRequest, ProbeIdRequest, ProbeIdentityRequest, TrialMessage,
};

/// Текущее время в секундах Unix.
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock")
        .as_secs() as i64
}

/// Причина отказа из деталей gRPC-статуса.
fn reason(status: &tonic::Status) -> String {
    redup_bootstrap_grpc::details(status)
        .reason
        .unwrap_or_default()
}

/// Клиент эталонной службы.
async fn client(port: u16) -> Result<TrialClient<Channel>> {
    let channel = Channel::from_shared(format!("http://127.0.0.1:{port}"))?
        .connect()
        .await?;
    Ok(TrialClient::new(channel))
}

/// Запрос с токеном; `None` — без заголовка.
fn request<T>(message: T, token: Option<&str>) -> tonic::Request<T> {
    let mut request = tonic::Request::new(message);
    if let Some(token) = token {
        request.metadata_mut().insert(
            "authorization",
            format!("Bearer {token}").parse().expect("a metadata value"),
        );
    }
    request
}

/// Список инструментов с токеном или без.
async fn mcp_tools(port: u16, token: Option<&str>) -> Result<Vec<String>> {
    let body = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
    let body = match token {
        Some(token) => post_auth(port, "/mcp", token, body).await?,
        None => post(port, "/mcp", body).await?,
    };
    let body = body.json();
    Ok(body["result"]["tools"]
        .as_array()
        .expect("the tools list")
        .iter()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect())
}

/// Вызов инструмента с токеном или без.
async fn mcp_call(port: u16, token: Option<&str>, name: &str, arguments: Value) -> Result<Value> {
    let body = json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {"name": name, "arguments": arguments},
    });
    let response = match token {
        Some(token) => post_auth(port, "/mcp", token, body).await?,
        None => post(port, "/mcp", body).await?,
    };
    Ok(response.json())
}

/// Конфигурация с включённой аутентификацией на gRPC.
fn grpc_config(grpc: u16, issuer: &str) -> String {
    format!(
        "bootstrap:\n\
         \x20 rest: ~\n\
         \x20 grpc:\n\
         \x20   host: 127.0.0.1\n\
         \x20   port: {grpc}\n\
         \x20   transcoding: ~\n\
         auth:\n\
         \x20 trustedIssuers: [{issuer}]\n\
         \x20 audience: trial\n"
    )
}

#[tokio::test]
async fn enforce_and_optional_cover_grpc_methods() -> Result<()> {
    let issuer = TestIssuer::start().await?;
    let grpc = free_port();
    let _trial = Trial::start(&grpc_config(grpc, issuer.issuer()), grpc).await?;
    let mut client = client(grpc).await?;

    let missing = client
        .uni_calling(request(TrialMessage::default(), None))
        .await
        .expect_err("a token is required");
    assert_eq!(missing.code(), tonic::Code::Unauthenticated);
    assert_eq!(reason(&missing), "AUTH_HEADER_MISSING");

    let token = issuer.token(json!({"aud": "trial"}));
    client
        .uni_calling(request(TrialMessage::default(), Some(&token)))
        .await
        .expect("a valid token");

    let other_audience = issuer.token(json!({"aud": "other"}));
    let mismatch = client
        .uni_calling(request(TrialMessage::default(), Some(&other_audience)))
        .await
        .expect_err("the audience does not match");
    assert_eq!(reason(&mismatch), "AUDIENCE_MISMATCH");

    let expired = issuer.token(json!({"aud": "trial", "exp": now() - 10}));
    let stale = client
        .uni_calling(request(TrialMessage::default(), Some(&expired)))
        .await
        .expect_err("the token is expired");
    assert_eq!(reason(&stale), "JWT_EXPIRED");

    let untrusted = issuer.token(json!({
        "aud": "trial",
        "iss": format!("{}/other", issuer.issuer()),
    }));
    let stranger = client
        .uni_calling(request(TrialMessage::default(), Some(&untrusted)))
        .await
        .expect_err("the issuer is not trusted");
    assert_eq!(reason(&stranger), "ISSUER_UNTRUSTED");

    let mut broken = token.clone();
    broken.pop();
    let replacement = if broken.ends_with('x') { 'y' } else { 'x' };
    broken.push(replacement);
    let invalid = client
        .uni_calling(request(TrialMessage::default(), Some(&broken)))
        .await
        .expect_err("the signature does not match");
    assert_eq!(reason(&invalid), "JWT_INVALID");

    let identifier = "1b4e28ba-2fa1-11d2-883f-0016d3cca427".to_owned();
    let anonymous = client
        .probe_id(request(
            ProbeIdRequest {
                value: identifier.clone(),
            },
            None,
        ))
        .await
        .expect("the method is anonymous");
    assert_eq!(anonymous.into_inner().value, identifier);

    client
        .probe_hash(request(
            ProbeHashRequest {
                value: "000000000000000000000000000000ff".to_owned(),
            },
            None,
        ))
        .await
        .expect("the method is optional");

    let identity = client
        .probe_identity(request(ProbeIdentityRequest {}, Some(&token)))
        .await
        .expect("a valid token")
        .into_inner();
    assert_eq!(identity.subject, "test-user");
    assert_eq!(identity.issuer, issuer.issuer());
    assert!(identity.token_length > 0);

    let anonymous_identity = client
        .probe_identity(request(ProbeIdentityRequest {}, None))
        .await
        .expect("the method is optional")
        .into_inner();
    assert!(anonymous_identity.subject.is_empty());
    assert_eq!(anonymous_identity.token_length, 0);

    let expired_identity = client
        .probe_identity(request(ProbeIdentityRequest {}, Some(&expired)))
        .await
        .expect("an expired token is ignored")
        .into_inner();
    assert!(expired_identity.subject.is_empty());
    assert_eq!(expired_identity.expired_subject, "test-user");

    let ignored = client
        .probe_identity(request(
            ProbeIdentityRequest {},
            Some(
                &issuer.token(json!({"aud": "trial", "iss": format!("{}/other", issuer.issuer())})),
            ),
        ))
        .await
        .expect("an invalid token is ignored");
    assert!(ignored.into_inner().subject.is_empty());
    Ok(())
}

#[tokio::test]
async fn missing_issuer_keys_are_unavailable_even_on_optional_methods() -> Result<()> {
    let issuer = TestIssuer::start().await?;
    let unreachable = "http://127.0.0.1:1";
    let grpc = free_port();
    let config = format!(
        "bootstrap:\n\
         \x20 rest: ~\n\
         \x20 grpc:\n\
         \x20   host: 127.0.0.1\n\
         \x20   port: {grpc}\n\
         \x20   transcoding: ~\n\
         auth:\n\
         \x20 trustedIssuers: [{unreachable}]\n\
         \x20 audience: trial\n"
    );
    let _trial = Trial::start(&config, grpc).await?;
    let mut client = client(grpc).await?;
    let token = issuer.token(json!({"aud": "trial", "iss": unreachable}));

    let status = client
        .uni_calling(request(TrialMessage::default(), Some(&token)))
        .await
        .expect_err("the issuer keys are unavailable");
    assert_eq!(status.code(), tonic::Code::Unavailable);
    assert_eq!(reason(&status), "AUTH_KEYS_UNAVAILABLE");

    let status = client
        .probe_hash(request(
            ProbeHashRequest {
                value: "000000000000000000000000000000ff".to_owned(),
            },
            Some(&token),
        ))
        .await
        .expect_err("key unavailability is not ignored on an optional method");
    assert_eq!(status.code(), tonic::Code::Unavailable);
    Ok(())
}

#[tokio::test]
async fn step_up_uses_the_policy_from_the_token() -> Result<()> {
    let issuer = TestIssuer::start().await?;
    let grpc = free_port();
    let _trial = Trial::start(&grpc_config(grpc, issuer.issuer()), grpc).await?;
    let mut client = client(grpc).await?;

    // Нет claim политики — step-up в realm'е выключен.
    let plain = issuer.token(json!({"aud": "trial"}));
    client
        .step_up_probe(request(ProbeIdentityRequest {}, Some(&plain)))
        .await
        .expect("step-up is off without a policy claim");

    let malformed = issuer.token(json!({"aud": "trial", "step_up": "oops"}));
    let status = client
        .step_up_probe(request(ProbeIdentityRequest {}, Some(&malformed)))
        .await
        .expect_err("the policy is malformed");
    assert_eq!(reason(&status), "STEP_UP_POLICY_INVALID");

    let wrong_acr = issuer.token(json!({
        "aud": "trial",
        "step_up": {"acr": "otp", "max_age": 60},
        "acr": "pwd",
        "auth_time": now() - 5,
    }));
    let status = client
        .step_up_probe(request(ProbeIdentityRequest {}, Some(&wrong_acr)))
        .await
        .expect_err("the acr does not match");
    assert_eq!(reason(&status), "STEP_UP_REQUIRED");

    let stale = issuer.token(json!({
        "aud": "trial",
        "step_up": {"acr": "otp", "max_age": 60},
        "acr": "otp",
        "auth_time": now() - 600,
    }));
    let status = client
        .step_up_probe(request(ProbeIdentityRequest {}, Some(&stale)))
        .await
        .expect_err("the authentication is stale");
    assert_eq!(reason(&status), "STEP_UP_REQUIRED");

    let fresh = issuer.token(json!({
        "aud": "trial",
        "step_up": {"acr": "otp", "max_age": 60},
        "acr": "otp",
        "auth_time": now() - 5,
    }));
    client
        .step_up_probe(request(ProbeIdentityRequest {}, Some(&fresh)))
        .await
        .expect("a fresh re-authentication");
    Ok(())
}

/// Конфигурация транскодинга с заданным режимом.
fn transcoding_config(grpc: u16, transcoding: u16, rest: u16, issuer: &str, mode: &str) -> String {
    format!(
        "bootstrap:\n\
         \x20 rest:\n\
         \x20   host: 127.0.0.1\n\
         \x20   port: {rest}\n\
         \x20 grpc:\n\
         \x20   host: 127.0.0.1\n\
         \x20   port: {grpc}\n\
         \x20   transcoding:\n\
         \x20     port: {transcoding}\n\
         auth:\n\
         \x20 trustedIssuers: [{issuer}]\n\
         \x20 audience: trial\n\
         \x20 surfaces:\n\
         \x20   grpc: \"off\"\n\
         \x20   transcoding: {mode}\n"
    )
}

#[tokio::test]
async fn transcoding_surface_follows_its_mode() -> Result<()> {
    let issuer = TestIssuer::start().await?;
    let transcode = json!({});
    let route = "/v1/trial/uni";

    let grpc = free_port();
    let transcoding = free_port();
    let rest = free_port();
    let _trial = Trial::start(
        &transcoding_config(grpc, transcoding, rest, issuer.issuer(), "enforce"),
        transcoding,
    )
    .await?;
    let denied = post(transcoding, route, transcode.clone()).await?;
    assert_eq!(denied.status, 401);
    let body = denied.json();
    assert_eq!(body["reason"], "AUTH_HEADER_MISSING");
    assert_eq!(body["status"], "UNAUTHENTICATED");
    assert_eq!(body["code"], 16);

    let token = issuer.token(json!({"aud": "trial"}));
    let allowed = post_auth(transcoding, route, &token, transcode.clone()).await?;
    assert_eq!(allowed.status, 200, "{}", allowed.body);

    // gRPC-поверхность выключена: тот же вызов без токена проходит.
    let mut client = client(grpc).await?;
    client
        .uni_calling(request(TrialMessage::default(), None))
        .await
        .expect("the gRPC surface is off");
    drop(_trial);

    let grpc = free_port();
    let transcoding = free_port();
    let rest = free_port();
    let _trial = Trial::start(
        &transcoding_config(grpc, transcoding, rest, issuer.issuer(), "shadow"),
        transcoding,
    )
    .await?;
    let shadow = post(transcoding, route, transcode.clone()).await?;
    assert_eq!(shadow.status, 200, "{}", shadow.body);
    // Опциональный метод на shadow-поверхности: невалидный токен только логируется.
    let optional_method = post_auth(
        transcoding,
        "/v1/trial/probe/hash",
        "broken",
        json!({"value": "000000000000000000000000000000ff"}),
    )
    .await?;
    assert_eq!(optional_method.status, 200, "{}", optional_method.body);
    let metrics = get(rest, "/metrics").await?;
    assert!(
        metrics
            .body
            .contains("trial_auth_requests_total{outcome=\"rejected\"}"),
        "{}",
        metrics.body
    );
    assert!(
        !metrics
            .body
            .contains("trial_auth_requests_total{outcome=\"ignored\"}"),
        "{}",
        metrics.body
    );
    drop(_trial);

    let grpc = free_port();
    let transcoding = free_port();
    let rest = free_port();
    let _trial = Trial::start(
        &transcoding_config(grpc, transcoding, rest, issuer.issuer(), "optional"),
        transcoding,
    )
    .await?;
    let optional = post(transcoding, route, transcode.clone()).await?;
    assert_eq!(optional.status, 200, "{}", optional.body);
    let ignored = post_auth(transcoding, route, "broken", transcode).await?;
    assert_eq!(ignored.status, 200, "{}", ignored.body);
    let metrics = get(rest, "/metrics").await?;
    assert!(
        metrics
            .body
            .contains("trial_auth_requests_total{outcome=\"optional\"}"),
        "{}",
        metrics.body
    );
    assert!(
        metrics
            .body
            .contains("trial_auth_requests_total{outcome=\"ignored\"}"),
        "{}",
        metrics.body
    );
    assert!(
        metrics.body.contains("trial_auth_token_validation_seconds"),
        "{}",
        metrics.body
    );
    Ok(())
}

/// Конфигурация MCP с заданным режимом.
fn mcp_config(mcp: u16, rest: u16, issuer: &str, mode: &str, extra: &str) -> String {
    format!(
        "bootstrap:\n\
         \x20 rest:\n\
         \x20   host: 127.0.0.1\n\
         \x20   port: {rest}\n\
         \x20 grpc: ~\n\
         mcp:\n\
         \x20 host: 127.0.0.1\n\
         \x20 port: {mcp}\n\
         auth:\n\
         \x20 trustedIssuers: [{issuer}]\n\
         \x20 audience: trial\n\
         \x20 surfaces:\n\
         \x20   grpc: \"off\"\n\
         \x20   mcp: {mode}\n{extra}"
    )
}

#[tokio::test]
async fn mcp_surface_authenticates_the_whole_request() -> Result<()> {
    let issuer = TestIssuer::start().await?;
    let token = issuer.token(json!({"aud": "trial"}));

    let mcp = free_port();
    let rest = free_port();
    let _trial = Trial::start(&mcp_config(mcp, rest, issuer.issuer(), "enforce", ""), mcp).await?;
    assert!(wait_tools_with(mcp, Some(&token)).await);

    let denied = post(mcp, "/mcp", initialize()).await?;
    assert_eq!(denied.status, 401);
    assert_eq!(denied.json()["reason"], "AUTH_HEADER_MISSING");
    let accepted = post_auth(mcp, "/mcp", &token, initialize()).await?;
    assert_eq!(accepted.status, 200, "{}", accepted.body);

    let names = mcp_tools(mcp, Some(&token)).await?;
    assert!(names.contains(&"probe_identity".to_owned()));
    // При принудительной аутентификации изменяющие инструменты публикуются.
    assert!(names.contains(&"fail".to_owned()));
    assert!(names.contains(&"proxy".to_owned()));

    let identity = mcp_call(mcp, Some(&token), "probe_identity", json!({})).await?;
    assert_eq!(identity["result"]["isError"], false, "{identity}");
    assert!(
        text(&identity).contains("\"subject\":\"test-user\""),
        "{identity}"
    );
    assert!(text(&identity).contains(issuer.issuer()), "{identity}");

    let step_up = mcp_call(mcp, Some(&token), "step_up_probe", json!({})).await?;
    assert_eq!(step_up["result"]["isError"], false, "{step_up}");
    drop(_trial);

    let mcp = free_port();
    let rest = free_port();
    let _trial = Trial::start(&mcp_config(mcp, rest, issuer.issuer(), "optional", ""), mcp).await?;
    assert!(wait_tools(mcp).await);
    let accepted = post(mcp, "/mcp", initialize()).await?;
    assert_eq!(accepted.status, 200, "{}", accepted.body);
    let names = mcp_tools(mcp, None).await?;
    // Без принудительной аутентификации изменяющие инструменты скрыты.
    assert!(!names.contains(&"fail".to_owned()));
    assert!(!names.contains(&"proxy".to_owned()));
    let identity = mcp_call(mcp, None, "probe_identity", json!({})).await?;
    assert_eq!(identity["result"]["isError"], false, "{identity}");
    assert!(!text(&identity).contains("test-user"), "{identity}");
    drop(_trial);

    let mcp = free_port();
    let rest = free_port();
    let _trial = Trial::start(&mcp_config(mcp, rest, issuer.issuer(), "shadow", ""), mcp).await?;
    assert!(wait_tools(mcp).await);
    let shadow = post(mcp, "/mcp", initialize()).await?;
    assert_eq!(shadow.status, 200, "{}", shadow.body);
    let metrics = get(rest, "/metrics").await?;
    assert!(
        metrics
            .body
            .contains("trial_auth_requests_total{outcome=\"rejected\"}"),
        "{}",
        metrics.body
    );
    Ok(())
}

#[tokio::test]
async fn rest_infrastructure_is_anonymous_always() -> Result<()> {
    let issuer = TestIssuer::start().await?;
    let rest = free_port();
    let config = format!(
        "bootstrap:\n\
         \x20 rest:\n\
         \x20   host: 127.0.0.1\n\
         \x20   port: {rest}\n\
         \x20 grpc: ~\n\
         auth:\n\
         \x20 trustedIssuers: [{issuer}]\n\
         \x20 audience: trial\n\
         \x20 surfaces:\n\
         \x20   rest: enforce\n",
        issuer = issuer.issuer()
    );
    let _trial = Trial::start(&config, rest).await?;
    for path in ["/readyz", "/info", "/config", "/metrics"] {
        let response = get(rest, path).await?;
        assert_eq!(response.status, 200, "{path}: {}", response.body);
    }
    Ok(())
}
