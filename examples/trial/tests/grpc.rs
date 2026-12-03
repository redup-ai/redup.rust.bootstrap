//! Сценарии gRPC с настоящим процессом эталонной службы: состояние, сведения, метрики,
//! контракт ошибки, цепочка вызовов, потоки, предел, крайний срок и идентификатор инстанса.

#![cfg(unix)]
#![allow(clippy::expect_used)]

use std::net::{SocketAddr, TcpListener};
use std::process::Stdio;
use std::time::Duration;

use futures_util::StreamExt as _;
use prost::Message as _;
use prost_types::FileDescriptorProto;
use redup_bootstrap_client::{ClientFactory, NoLoad, Settings};
use redup_bootstrap_grpc::contracts::grpc::health::v1::health_client::HealthClient as GeneratedHealth;
use redup_bootstrap_grpc::contracts::grpc::health::v1::{HealthCheckRequest, HealthListRequest};
use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::dump_filter::StatusFlags;
use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::network_traffic_request::PayloadProperties;
use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::{
    ChangeGlobalLoggingCommand, DumpFilter, HaltCommand, LogLevel, MemoryDiagnosticsRequest,
    NetworkRequestRequest, NetworkTrafficRequest,
};
use redup_bootstrap_grpc::{CallContext, INSTANCE_HEADER, details};
use redup_primitives::Address;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_stream::wrappers::ReceiverStream;
use tonic::transport::Channel;
use tonic_reflection::pb::v1::server_reflection_request::MessageRequest;
use tonic_reflection::pb::v1::server_reflection_response::MessageResponse;
use tonic_reflection::pb::v1::{ServerReflectionRequest, server_reflection_client};
use trial::contract::generated::trial_client::TrialClient;
use trial::contract::generated::{ProxyRequest, TrialMessage};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Предел ожидания запуска службы.
const STARTUP: Duration = Duration::from_secs(60);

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

/// Запущенная служба: процесс, строки журнала и адреса.
struct Trial {
    child: tokio::process::Child,
    output: tokio::sync::mpsc::UnboundedReceiver<String>,
    _rest: SocketAddr,
    grpc: SocketAddr,
    _directory: tempfile::TempDir,
    _guard: tokio::sync::OwnedMutexGuard<()>,
    _lock: std::fs::File,
}

impl Drop for Trial {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
    }
}

impl Trial {
    /// Строки журнала, содержащие `needle`, пока их не наберётся `count` или не истечёт срок.
    async fn output_with(&mut self, needle: &str, count: usize) -> Vec<String> {
        let mut found = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
        while found.len() < count {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            match tokio::time::timeout(left, self.output.recv()).await {
                Ok(Some(line)) => {
                    if line.contains(needle) {
                        found.push(line);
                    }
                }
                _ => break,
            }
        }
        found
    }

    /// Ждёт завершения процесса и возвращает код выхода.
    async fn wait_exit(&mut self) -> Result<i32> {
        let status = self.child.wait().await?;
        Ok(status.code().unwrap_or(-1))
    }

    /// Адрес gRPC-службы как адрес платформы.
    fn grpc_address(&self) -> Address {
        Address::parse(&self.grpc.to_string()).expect("the address is valid")
    }
}

/// Свободный порт на петлевом интерфейсе.
fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("a free port")
        .local_addr()
        .expect("the local address")
        .port()
}

/// Запускает службу; `extra` — дополнительные строки секции `grpc` (с отступом четыре пробела).
async fn start(extra: &str) -> Result<Trial> {
    let guard = std::sync::Arc::clone(
        SERIAL.get_or_init(|| std::sync::Arc::new(tokio::sync::Mutex::new(()))),
    )
    .lock_owned()
    .await;
    let lock = lock_trial();
    let directory = tempfile::tempdir()?;
    let rest = free_port();
    let grpc = free_port();
    let transcoding = free_port();
    let config = format!(
        "bootstrap:\n\
         \x20 rest:\n\
         \x20   host: 127.0.0.1\n\
         \x20   port: {rest}\n\
         \x20 grpc:\n\
         \x20   host: 127.0.0.1\n\
         \x20   port: {grpc}\n\
         \x20   transcoding:\n\
         \x20     port: {transcoding}\n\
         {extra}\
         \x20 logs:\n\
         \x20   template: json\n\
         workerSettings:\n\
         \x20 drain: 0s\n"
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
    let grpc = SocketAddr::from(([127, 0, 0, 1], grpc));
    let deadline = tokio::time::Instant::now() + STARTUP;
    let address = Address::parse(&grpc.to_string()).expect("the address is valid");
    let context = CallContext::root();
    loop {
        let ready = if let Ok(mut client) = TrialClient::connect(format!("http://{grpc}")).await
            && client.uni_calling(TrialMessage::default()).await.is_ok()
        {
            // Слушатель поднимается раньше модулей: ждём, пока служба станет готова.
            match factory().health(&address) {
                Ok(mut health) => health
                    .check(&context, "")
                    .await
                    .is_ok_and(|response| response.status == 1),
                Err(_) => false,
            }
        } else {
            false
        };
        if ready {
            break;
        }
        if tokio::time::Instant::now() > deadline {
            return Err("the service did not start in time".into());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let rest = SocketAddr::from(([127, 0, 0, 1], rest));
    Ok(Trial {
        child,
        output,
        _rest: rest,
        grpc,
        _directory: directory,
        _guard: guard,
        _lock: lock,
    })
}

/// Фабрика клиентов с умолчаниями.
fn factory() -> ClientFactory {
    ClientFactory::new(Settings::default(), std::sync::Arc::new(NoLoad))
}

/// Клиент эталонной службы к запущенному процессу.
async fn client(trial: &Trial) -> Result<TrialClient<Channel>> {
    Ok(TrialClient::connect(format!("http://{}", trial.grpc)).await?)
}

#[tokio::test]
async fn health_names_answer_and_unknown_is_not_found() -> Result<()> {
    let trial = start("").await?;
    let mut health = factory().health(&trial.grpc_address())?;
    let context = CallContext::root();
    for name in [
        "",
        "*",
        "readiness",
        "liveness",
        "Storage",
        "trial.v1.Trial",
    ] {
        let response = health.check(&context, name).await?;
        assert_eq!(response.status, 1, "the name {name} is not serving");
    }
    let error = health
        .check(&context, "unknown-service")
        .await
        .expect_err("the name is unknown");
    assert_eq!(error.code(), tonic::Code::NotFound);

    // Стандартная служба: список известных имён и наблюдение за неизвестным без разрыва.
    let mut generated = GeneratedHealth::connect(format!("http://{}", trial.grpc)).await?;
    let list = generated.list(HealthListRequest {}).await?;
    assert!(list.into_inner().statuses.contains_key("trial.v1.Trial"));
    let mut watch = generated
        .watch(HealthCheckRequest {
            service: "unknown-service".to_owned(),
        })
        .await?
        .into_inner();
    let first = tokio::time::timeout(Duration::from_secs(1), watch.message())
        .await??
        .ok_or("the watch stream is closed")?;
    assert_eq!(first.status, 3, "the unknown service is SERVICE_UNKNOWN");
    Ok(())
}

#[tokio::test]
async fn a_large_message_crosses_the_server_boundary() -> Result<()> {
    let trial = start("").await?;
    // Клиентский предел поднят вручную: проверяется приём на сервере.
    let mut client = TrialClient::connect(format!("http://{}", trial.grpc))
        .await?
        .max_decoding_message_size(1024 * 1024 * 1024);
    let payload = vec![0x5a; 5 * 1024 * 1024];
    let response = client
        .uni_calling(TrialMessage {
            payload: payload.clone(),
            ..TrialMessage::default()
        })
        .await?;
    assert_eq!(response.into_inner().payload, payload);
    Ok(())
}

#[tokio::test]
async fn instance_id_comes_in_trailers() -> Result<()> {
    let trial = start("").await?;
    let mut health = factory().health(&trial.grpc_address())?;
    let response = health.check(&CallContext::root(), "").await?;
    let _ = response;
    // Метка трейлера доступна только через сгенерированный клиент: типовая ручка её не отдаёт.
    let mut generated = GeneratedHealth::connect(format!("http://{}", trial.grpc)).await?;
    let reply = generated
        .check(HealthCheckRequest {
            service: String::new(),
        })
        .await?;
    let instance_id = reply
        .metadata()
        .get(INSTANCE_HEADER)
        .and_then(|value| value.to_str().ok())
        .expect("the instance id is in the trailers");
    assert!(!instance_id.is_empty());
    Ok(())
}

#[tokio::test]
async fn info_lists_the_grpc_service_and_the_build_time() -> Result<()> {
    let trial = start("").await?;
    let mut info = factory().info(&trial.grpc_address())?;
    let instance = info.explain(&CallContext::root()).await?;
    let bootstrap = instance.bootstrap.expect("the bootstrap info");
    assert!(bootstrap.build_time.is_some());
    let api = instance
        .modules
        .iter()
        .find(|module| module.name == "Api")
        .expect("the Api module");
    assert_eq!(api.exposed_grpc_services, vec!["trial.v1.Trial".to_owned()]);
    assert!(!instance.instance_id.is_empty());
    Ok(())
}

#[tokio::test]
async fn metrics_count_grpc_calls() -> Result<()> {
    let trial = start("").await?;
    let mut client = client(&trial).await?;
    client.uni_calling(TrialMessage::default()).await?;
    let mut metrics = factory().metrics(&trial.grpc_address())?;
    let text = metrics.get_metrics(&CallContext::root()).await?;
    assert!(
        text.contains("grpc_server_started_total{grpc_type=\"unary\"}"),
        "{text}"
    );
    assert!(
        text.contains(
            "grpc_server_handled_total{grpc_code=\"OK\",grpc_method=\"/trial.v1.Trial/UniCalling\"}"
        ),
        "{text}"
    );
    Ok(())
}

#[tokio::test]
async fn public_error_carries_reason_and_user_text() -> Result<()> {
    let trial = start("").await?;
    let mut client = client(&trial).await?;
    let error = client
        .uni_calling(TrialMessage {
            fail_public: true,
            ..TrialMessage::default()
        })
        .await
        .expect_err("the call fails");
    assert_eq!(error.code(), tonic::Code::NotFound);
    let parsed = details(&error);
    assert_eq!(parsed.reason.as_deref(), Some("TRIAL_MISSING"));
    assert_eq!(parsed.domain.as_deref(), Some("trial"));
    assert_eq!(parsed.path.as_deref(), Some("trial"));
    assert_eq!(
        parsed.public_message.as_deref(),
        Some("the trial item is missing")
    );
    Ok(())
}

#[tokio::test]
async fn internal_error_carries_the_debug_info() -> Result<()> {
    let trial = start("").await?;
    let mut client = client(&trial).await?;
    let error = client
        .uni_calling(TrialMessage {
            fail_internal: true,
            ..TrialMessage::default()
        })
        .await
        .expect_err("the call fails");
    assert_eq!(error.code(), tonic::Code::Internal);
    let parsed = details(&error);
    assert_eq!(parsed.path.as_deref(), Some("trial"));
    assert!(
        parsed
            .debug
            .as_deref()
            .is_some_and(|debug| debug.contains("the trial source is broken")),
        "{parsed:?}"
    );
    Ok(())
}

#[tokio::test]
async fn proxy_accumulates_the_path_and_keeps_the_correlation() -> Result<()> {
    let mut trial = start("").await?;
    let mut client = client(&trial).await?;
    let correlation = "chain-test-correlation";
    let mut request = tonic::Request::new(ProxyRequest {
        address: trial.grpc.to_string(),
        fail_public: true,
        ..ProxyRequest::default()
    });
    request
        .metadata_mut()
        .insert("x-correlation-id", correlation.parse()?);
    let error = client.proxy(request).await.expect_err("the call fails");
    assert_eq!(error.code(), tonic::Code::NotFound);
    let parsed = details(&error);
    assert_eq!(parsed.path.as_deref(), Some("trial/trial"));
    let lines = trial.output_with(correlation, 2).await;
    assert!(
        lines.len() >= 2,
        "the correlation is not in both hops: {lines:?}"
    );
    Ok(())
}

#[tokio::test]
async fn stream_delivers_all_messages() -> Result<()> {
    let trial = start("").await?;
    let mut client = client(&trial).await?;
    let mut stream = client
        .count_down(trial::contract::generated::CountDownRequest { from: 3, count: 3 })
        .await?
        .into_inner();
    let mut numbers = Vec::new();
    while let Some(message) = stream.message().await? {
        numbers.push(String::from_utf8(message.payload)?);
    }
    assert_eq!(numbers, vec!["3", "4", "5"]);
    Ok(())
}

#[tokio::test]
async fn the_concurrent_limit_rejects_the_extra_call() -> Result<()> {
    let trial = start("    concurrentRequestsLimit: 1\n").await?;
    let mut first = client(&trial).await?;
    let mut second = client(&trial).await?;
    let slow = tokio::spawn(async move {
        first
            .uni_calling(TrialMessage {
                delay_ms: 400,
                ..TrialMessage::default()
            })
            .await
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let error = second
        .uni_calling(TrialMessage::default())
        .await
        .expect_err("the limit is reached");
    assert_eq!(error.code(), tonic::Code::ResourceExhausted);
    slow.await??;
    Ok(())
}

#[tokio::test]
async fn the_deadline_is_enforced_on_the_server() -> Result<()> {
    let trial = start("").await?;
    let mut client = client(&trial).await?;
    // Прогрев: к моменту крайнего срока соединение уже установлено.
    client.uni_calling(TrialMessage::default()).await?;
    let mut request = tonic::Request::new(TrialMessage {
        delay_ms: 2000,
        ..TrialMessage::default()
    });
    request.set_timeout(Duration::from_millis(200));
    let error = client
        .uni_calling(request)
        .await
        .expect_err("the deadline is exceeded");
    // Сервер отменяет обработчик по токену; клиент видит отмену, а свой крайний срок
    // типовой клиент платформы превращает в `DEADLINE_EXCEEDED` на своей стороне.
    // Запись в журнал на стороне сервера зависит от момента закрытия потока и проверяется
    // сценариями ошибок; здесь важно, что вызов не дошёл до успешного ответа.
    assert_eq!(error.code(), tonic::Code::Cancelled);
    Ok(())
}

#[tokio::test]
async fn memory_diagnostics_collects_on_request() -> Result<()> {
    let trial = start("").await?;
    let mut control = factory().control(&trial.grpc_address())?;
    let context = CallContext::root();

    let info = control
        .memory_diagnostics(&context, MemoryDiagnosticsRequest { collect: false })
        .await?;
    assert!(info.working_set > 0);
    assert!(info.current_collection.is_none());

    let info = control
        .memory_diagnostics(&context, MemoryDiagnosticsRequest { collect: true })
        .await?;
    assert!(info.working_set > 0);
    if cfg!(feature = "mimalloc") || cfg!(target_env = "gnu") {
        let collection = info
            .current_collection
            .expect("the allocator reports the collection result");
        assert!(collection.collected >= 0);
        assert!(collection.elapsed.is_some());
    }
    Ok(())
}

#[tokio::test]
async fn control_streams_the_journal_and_stops_the_instance() -> Result<()> {
    let mut trial = start("").await?;
    let mut control = factory().control(&trial.grpc_address())?;
    let context = CallContext::root();
    control
        .change_global_logging(
            &context,
            ChangeGlobalLoggingCommand {
                level: LogLevel::Debug as i32,
                template: None,
            },
        )
        .await?;
    let mut logs = control.consume_logs(&context, LogLevel::Trace).await?;
    let mut client = client(&trial).await?;
    let _ = client
        .uni_calling(TrialMessage {
            fail_public: true,
            ..TrialMessage::default()
        })
        .await;
    let message = tokio::time::timeout(
        Duration::from_secs(3),
        futures_util::StreamExt::next(&mut logs),
    )
    .await?
    .ok_or("the log stream is closed")??;
    assert!(!message.message.is_empty());

    control
        .halt(
            &context,
            HaltCommand {
                delay: None,
                message: Some("stopped by the test".to_owned()),
                fail_fast: false,
                inflate_memory: false,
            },
        )
        .await?;
    let code = trial.wait_exit().await?;
    assert_eq!(code, 0, "the instance did not stop cleanly");
    Ok(())
}

#[tokio::test]
async fn reflection_serves_the_bound_contracts() -> Result<()> {
    let trial = start("").await?;
    let channel = Channel::from_shared(format!("http://{}", trial.grpc))?
        .connect()
        .await?;
    let mut client = server_reflection_client::ServerReflectionClient::new(channel);
    let (sender, receiver) = tokio::sync::mpsc::channel(4);
    let mut stream = client
        .server_reflection_info(ReceiverStream::new(receiver))
        .await?
        .into_inner();
    sender
        .send(ServerReflectionRequest {
            host: String::new(),
            message_request: Some(MessageRequest::ListServices(String::new())),
        })
        .await?;
    let response = stream.message().await?.ok_or("the reflection is closed")?;
    let Some(MessageResponse::ListServicesResponse(list)) = response.message_response else {
        return Err("the list of services is expected".into());
    };
    let names: Vec<&str> = list
        .service
        .iter()
        .map(|service| service.name.as_str())
        .collect();
    for name in [
        "trial.v1.Trial",
        "redup.bootstrap.v1.Info",
        "grpc.health.v1.Health",
        "grpc.reflection.v1.ServerReflection",
    ] {
        assert!(names.contains(&name), "{name} is missing: {names:?}");
    }
    sender
        .send(ServerReflectionRequest {
            host: String::new(),
            message_request: Some(MessageRequest::FileContainingSymbol(
                "trial.v1.Trial".to_owned(),
            )),
        })
        .await?;
    let response = stream.message().await?.ok_or("the reflection is closed")?;
    let Some(MessageResponse::FileDescriptorResponse(files)) = response.message_response else {
        return Err("the file descriptors are expected".into());
    };
    let descriptor = FileDescriptorProto::decode(files.file_descriptor_proto[0].as_slice())?;
    assert_eq!(descriptor.name(), "trial.proto");
    Ok(())
}

/// Фильтр дампа успешных вызовов метода `UniCalling`.
fn dump_filter(status: StatusFlags) -> DumpFilter {
    DumpFilter {
        method: Some("UniCalling".to_owned()),
        status_filter: status as i32,
        exception_name: None,
        keep_request: true,
        keep_response: true,
        limit: 1,
    }
}

#[tokio::test]
async fn dump_returns_the_bodies_of_a_successful_call() -> Result<()> {
    let trial = start("").await?;
    let mut control = factory().control(&trial.grpc_address())?;
    let mut dumps = control
        .dump_requests(&CallContext::root(), dump_filter(StatusFlags::All))
        .await?;
    let message = TrialMessage {
        payload: b"hello".to_vec(),
        ..TrialMessage::default()
    };
    let response = client(&trial)
        .await?
        .uni_calling(message.clone())
        .await?
        .into_inner();
    let item = tokio::time::timeout(Duration::from_secs(10), dumps.next())
        .await?
        .ok_or("a dump is expected")??;
    assert!(item.method.ends_with("/UniCalling"), "{}", item.method);
    let request = item.request.ok_or("a request body")?;
    assert_eq!(request.r#type, "trial.v1.TrialMessage");
    assert_eq!(request.body, message.encode_to_vec());
    let body = item.response.ok_or("a response body")?;
    assert_eq!(body.r#type, "trial.v1.TrialMessage");
    assert_eq!(body.body, response.encode_to_vec());
    assert!(item.exception.is_none());
    assert!(
        tokio::time::timeout(Duration::from_secs(10), dumps.next())
            .await?
            .is_none(),
        "the limit closes the stream"
    );
    Ok(())
}

#[tokio::test]
async fn dump_returns_an_internal_error_without_bodies() -> Result<()> {
    let trial = start("").await?;
    let mut control = factory().control(&trial.grpc_address())?;
    let mut dumps = control
        .dump_requests(
            &CallContext::root(),
            dump_filter(StatusFlags::InternalException),
        )
        .await?;
    let message = TrialMessage {
        fail_internal: true,
        ..TrialMessage::default()
    };
    let outcome = client(&trial).await?.uni_calling(message).await;
    assert!(outcome.is_err(), "the call must fail");
    let item = tokio::time::timeout(Duration::from_secs(10), dumps.next())
        .await?
        .ok_or("a dump is expected")??;
    assert!(item.request.is_none());
    assert!(item.response.is_none());
    let exception = item.exception.ok_or("an exception")?;
    assert_eq!(exception.r#type, "INTERNAL");
    assert!(exception.is_internal);
    assert_eq!(exception.message, "the trial source is broken");
    assert!(exception.stack_trace.is_some(), "the stack is expected");
    Ok(())
}

#[tokio::test]
async fn dump_unpacks_compressed_bodies() -> Result<()> {
    let trial = start("").await?;
    let mut control = factory().control(&trial.grpc_address())?;
    let mut dumps = control
        .dump_requests(&CallContext::root(), dump_filter(StatusFlags::All))
        .await?;
    let mut client = TrialClient::connect(format!("http://{}", trial.grpc))
        .await?
        .send_compressed(tonic::codec::CompressionEncoding::Gzip)
        .accept_compressed(tonic::codec::CompressionEncoding::Gzip);
    let message = TrialMessage {
        payload: vec![7; 4096],
        ..TrialMessage::default()
    };
    let response = client.uni_calling(message.clone()).await?.into_inner();
    let item = tokio::time::timeout(Duration::from_secs(10), dumps.next())
        .await?
        .ok_or("a dump is expected")??;
    assert_eq!(
        item.request.ok_or("a request body")?.body,
        message.encode_to_vec()
    );
    assert_eq!(
        item.response.ok_or("a response body")?.body,
        response.encode_to_vec()
    );
    Ok(())
}

#[tokio::test]
async fn dump_marks_a_transit_error_as_external() -> Result<()> {
    let trial = start("").await?;
    let mut control = factory().control(&trial.grpc_address())?;
    let mut filter = dump_filter(StatusFlags::ExternalException);
    filter.method = Some("Proxy".to_owned());
    let mut dumps = control.dump_requests(&CallContext::root(), filter).await?;
    let outcome = client(&trial)
        .await?
        .proxy(ProxyRequest {
            address: trial.grpc.to_string(),
            fail_internal: true,
            ..ProxyRequest::default()
        })
        .await;
    assert!(outcome.is_err(), "the neighbour fails");
    let item = tokio::time::timeout(Duration::from_secs(10), dumps.next())
        .await?
        .ok_or("a dump is expected")??;
    let exception = item.exception.ok_or("an exception")?;
    assert!(!exception.is_internal, "the error came from the neighbour");
    assert_eq!(exception.r#type, "INTERNAL");
    assert_eq!(exception.message, "the trial source is broken");
    Ok(())
}

#[tokio::test]
async fn traffic_echoes_and_generates_payloads() -> Result<()> {
    let trial = start("").await?;
    let mut control = factory().control(&trial.grpc_address())?;
    let context = CallContext::root();
    let echoed = control
        .network_traffic_diagnostics(
            &context,
            NetworkTrafficRequest {
                incoming_payload: b"abc".to_vec(),
                outgoing_payload: None,
            },
        )
        .await?;
    assert_eq!(echoed.outgoing_payload, b"abc");
    let compressible = control
        .network_traffic_diagnostics(
            &context,
            NetworkTrafficRequest {
                incoming_payload: Vec::new(),
                outgoing_payload: Some(PayloadProperties {
                    size: 4096,
                    compressible: true,
                }),
            },
        )
        .await?;
    assert_eq!(compressible.outgoing_payload.len(), 4096);
    assert!(compressible.outgoing_payload.iter().all(|byte| *byte == 42));
    let random = control
        .network_traffic_diagnostics(
            &context,
            NetworkTrafficRequest {
                incoming_payload: Vec::new(),
                outgoing_payload: Some(PayloadProperties {
                    size: 4096,
                    compressible: false,
                }),
            },
        )
        .await?;
    assert_eq!(random.outgoing_payload.len(), 4096);
    assert!(random.outgoing_payload.iter().any(|byte| *byte != 42));
    let repeated = control
        .network_traffic_diagnostics(
            &context,
            NetworkTrafficRequest {
                incoming_payload: Vec::new(),
                outgoing_payload: Some(PayloadProperties {
                    size: 4096,
                    compressible: false,
                }),
            },
        )
        .await?;
    assert_eq!(random.outgoing_payload, repeated.outgoing_payload);
    Ok(())
}

#[tokio::test]
async fn request_diagnostics_returns_headers_deadline_and_trails() -> Result<()> {
    let trial = start("").await?;
    let mut control = factory().control(&trial.grpc_address())?;
    let context = CallContext::root();
    let request = NetworkRequestRequest {
        route: Vec::new(),
        delay: Some(prost_types::Duration {
            seconds: 0,
            nanos: 50_000_000,
        }),
        exception_type: None,
        echo_message: Some("hello".to_owned()),
        trails: [("x-trail".to_owned(), "value".to_owned())]
            .into_iter()
            .collect(),
    };
    let started = std::time::Instant::now();
    let outcome = control
        .network_request_diagnostics_parts(&context, request)
        .await?;
    assert!(started.elapsed() >= Duration::from_millis(50));
    assert_eq!(
        outcome
            .response
            .request_headers
            .get("redup-bootstrap-chain-level")
            .map(String::as_str),
        Some("1")
    );
    assert_eq!(
        outcome.response.request_headers.get("x-correlation-id"),
        Some(&context.correlation_id().to_owned())
    );
    assert!(
        outcome.response.dead_line.is_some(),
        "the deadline is expected"
    );
    assert_eq!(
        outcome
            .trailers
            .get("x-trail")
            .and_then(|value| value.to_str().ok()),
        Some("value")
    );
    assert!(outcome.headers.get("x-trail").is_none());
    Ok(())
}

#[tokio::test]
async fn request_diagnostics_throws_the_named_exception() -> Result<()> {
    let trial = start("").await?;
    let mut control = factory().control(&trial.grpc_address())?;
    let context = CallContext::root();
    let memory = NetworkRequestRequest {
        route: Vec::new(),
        delay: None,
        exception_type: Some("OutOfMemoryException".to_owned()),
        echo_message: None,
        trails: [("x-trail".to_owned(), "value".to_owned())]
            .into_iter()
            .collect(),
    };
    let error = control
        .network_request_diagnostics_parts(&context, memory)
        .await
        .expect_err("the exception is expected");
    assert_eq!(error.code(), tonic::Code::ResourceExhausted);
    assert_eq!(error.message(), "Default message");
    assert_eq!(
        error
            .status()
            .metadata()
            .get("x-trail")
            .and_then(|value| value.to_str().ok()),
        Some("value")
    );
    let deadline = NetworkRequestRequest {
        route: Vec::new(),
        delay: None,
        exception_type: Some("DeadlineExceeded".to_owned()),
        echo_message: Some("late".to_owned()),
        trails: Default::default(),
    };
    let error = control
        .network_request_diagnostics_parts(&context, deadline)
        .await
        .expect_err("the exception is expected");
    assert_eq!(error.code(), tonic::Code::DeadlineExceeded);
    assert_eq!(error.message(), "late");
    Ok(())
}

#[tokio::test]
async fn request_diagnostics_walks_the_route_chain() -> Result<()> {
    let trial = start("").await?;
    let mut control = factory().control(&trial.grpc_address())?;
    let context = CallContext::root();
    let request = NetworkRequestRequest {
        route: vec![trial.grpc.to_string()],
        delay: None,
        exception_type: None,
        echo_message: Some("chain".to_owned()),
        trails: [("x-trail".to_owned(), "value".to_owned())]
            .into_iter()
            .collect(),
    };
    let outcome = control
        .network_request_diagnostics_parts(&context, request)
        .await?;
    assert_eq!(
        outcome
            .response
            .request_headers
            .get("redup-bootstrap-chain-level")
            .map(String::as_str),
        Some("2")
    );
    assert_eq!(
        outcome.response.request_headers.get("x-correlation-id"),
        Some(&context.correlation_id().to_owned())
    );
    assert!(outcome.response.dead_line.is_some());
    assert!(
        outcome.trailers.get("x-trail").is_none(),
        "the route does not carry trails"
    );
    Ok(())
}
