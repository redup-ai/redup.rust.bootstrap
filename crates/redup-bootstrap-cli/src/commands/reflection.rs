//! Команда `reflection`: выгрузка proto-контрактов через gRPC-отражение.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::Duration;

use prost::Message as _;
use prost_types::{
    DescriptorProto, EnumDescriptorProto, FieldDescriptorProto, FileDescriptorProto,
};
use redup_cliar::{Command, Context, Error, Result};
use redup_primitives::Address;
use tonic_reflection::pb::v1alpha::server_reflection_client::ServerReflectionClient;
use tonic_reflection::pb::v1alpha::server_reflection_request::MessageRequest;
use tonic_reflection::pb::v1alpha::server_reflection_response::MessageResponse;
use tonic_reflection::pb::v1alpha::{ServerReflectionRequest, ServerReflectionResponse};

use crate::common::{DEFAULT_ADDRESS, factory, parse_address};

/// Аргументы `reflection`.
#[derive(Debug, clap::Args, schemars::JsonSchema)]
pub(crate) struct ReflectionArgs {
    /// Instance address.
    #[arg(default_value = DEFAULT_ADDRESS, value_parser = parse_address)]
    #[schemars(with = "String")]
    pub address: Address,
    /// Dump proto-files.
    #[arg(long)]
    pub dump: bool,
}

impl Command for ReflectionArgs {
    async fn run(self, context: Context) -> Result<()> {
        let channel = factory(Duration::from_secs(15), Duration::from_secs(15 * 60))
            .channel(&self.address)
            .map_err(|error| Error::internal(error.to_string()))?;
        let mut client = ServerReflectionClient::new(channel);

        let services = list_services(&mut client).await?;
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for service in &services {
            let response = request(
                &mut client,
                MessageRequest::FileContainingSymbol(service.clone()),
            )
            .await?;
            match response.message_response {
                Some(MessageResponse::FileDescriptorResponse(response)) => {
                    for bytes in response.file_descriptor_proto {
                        if let Ok(descriptor) = FileDescriptorProto::decode(bytes.as_slice())
                            && seen.insert(descriptor.name.clone())
                        {
                            files.push((descriptor.name.clone().unwrap_or_default(), bytes));
                        }
                    }
                }
                Some(MessageResponse::ErrorResponse(error)) => {
                    tracing::info!(
                        "# Service {service} couldn't be printed. {}",
                        error.error_message
                    );
                }
                _ => {}
            }
        }

        if self.dump {
            let directory = PathBuf::from("dump");
            std::fs::create_dir_all(&directory)
                .map_err(|error| Error::internal(format!("failed to create dump: {error}")))?;
            for (name, bytes) in &files {
                let descriptor = FileDescriptorProto::decode(bytes.as_slice())
                    .map_err(|error| Error::internal(error.to_string()))?;
                let text = proto_text(&descriptor);
                let path = directory.join(name);
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|error| Error::internal(error.to_string()))?;
                }
                if path.exists() {
                    let cached =
                        std::fs::read(&path).map_err(|error| Error::internal(error.to_string()))?;
                    if cached == text.as_bytes() {
                        tracing::info!("  {name}: already dumped");
                    } else {
                        tracing::info!(
                            "  {name}: not the same!!! cached.len={}, current.len={}. Skipped",
                            cached.len(),
                            text.len()
                        );
                    }
                    continue;
                }
                std::fs::write(&path, &text).map_err(|error| Error::internal(error.to_string()))?;
                tracing::info!("  {name}: pushed");
            }
            tracing::info!("Dumped successfully.");
            let _ = context;
            return Ok(());
        }

        context.line("All grpc-services in instance:")?;
        for service in &services {
            context.line(format!("  * {service}"))?;
        }
        for (name, bytes) in &files {
            let descriptor = FileDescriptorProto::decode(bytes.as_slice())
                .map_err(|error| Error::internal(error.to_string()))?;
            context.line(format!("\n# File {name}:"))?;
            context.write(&proto_text(&descriptor))?;
        }
        Ok(())
    }
}

/// Список служб инстанса.
async fn list_services(
    client: &mut ServerReflectionClient<tonic::transport::Channel>,
) -> Result<Vec<String>> {
    let response = request(client, MessageRequest::ListServices(String::new())).await?;
    match response.message_response {
        Some(MessageResponse::ListServicesResponse(response)) => Ok(response
            .service
            .into_iter()
            .map(|service| service.name)
            .collect()),
        _ => Err(Error::internal("reflection returned no service list")),
    }
}

/// Один запрос отражения на отдельном потоке.
async fn request(
    client: &mut ServerReflectionClient<tonic::transport::Channel>,
    request: MessageRequest,
) -> Result<ServerReflectionResponse> {
    let (sender, receiver) = tokio::sync::mpsc::channel(1);
    let message = ServerReflectionRequest {
        host: String::new(),
        message_request: Some(request),
    };
    sender
        .send(message)
        .await
        .map_err(|_| Error::internal("reflection sender is closed"))?;
    drop(sender);
    let mut stream = client
        .server_reflection_info(tokio_stream::wrappers::ReceiverStream::new(receiver))
        .await
        .map_err(|error| Error::internal(error.to_string()))?
        .into_inner();
    stream
        .message()
        .await
        .map_err(|error| Error::internal(error.to_string()))?
        .ok_or_else(|| Error::internal("reflection returned no response"))
}

/// Синтезированный текст proto-файла.
fn proto_text(file: &FileDescriptorProto) -> String {
    let mut text = String::new();
    if let Some(syntax) = &file.syntax {
        let _ = writeln!(text, "syntax = \"{syntax}\";");
    }
    if let Some(package) = &file.package
        && !package.is_empty()
    {
        let _ = writeln!(text, "package {package};");
    }
    for dependency in &file.dependency {
        let _ = writeln!(text, "import \"{dependency}\";");
    }
    for service in &file.service {
        let _ = writeln!(text);
        let _ = writeln!(text, "service {} {{", named(&service.name));
        for method in &service.method {
            let input = local_name(method.input_type.as_deref().unwrap_or(""));
            let output = local_name(method.output_type.as_deref().unwrap_or(""));
            let input = if method.client_streaming.unwrap_or(false) {
                format!("stream {input}")
            } else {
                input
            };
            let output = if method.server_streaming.unwrap_or(false) {
                format!("stream {output}")
            } else {
                output
            };
            let _ = writeln!(
                text,
                "    rpc {} ({input}) returns ({output});",
                named(&method.name)
            );
        }
        let _ = writeln!(text, "}}");
    }
    for message in &file.message_type {
        render_message(&mut text, message, 0);
    }
    for enumeration in &file.enum_type {
        render_enum(&mut text, enumeration, 0);
    }
    text
}

/// Сообщение и его вложенные типы.
fn render_message(text: &mut String, message: &DescriptorProto, depth: usize) {
    let indent = "    ".repeat(depth);
    let _ = writeln!(text, "\n{indent}message {} {{", named(&message.name));
    for field in &message.field {
        let _ = writeln!(text, "{indent}    {};", field_text(field));
    }
    for nested in &message.nested_type {
        render_message(text, nested, depth + 1);
    }
    for enumeration in &message.enum_type {
        render_enum(text, enumeration, depth + 1);
    }
    let _ = writeln!(text, "{indent}}}");
}

/// Поле сообщения.
fn field_text(field: &FieldDescriptorProto) -> String {
    let label = match field.label.unwrap_or(1) {
        3 => "repeated ",
        2 => "required ",
        _ => "",
    };
    let kind = if let Some(type_name) = &field.type_name {
        local_name(type_name)
    } else {
        match field.r#type.unwrap_or(1) {
            3 => "int64".to_owned(),
            4 => "uint64".to_owned(),
            5 => "int32".to_owned(),
            6 => "fixed64".to_owned(),
            7 => "fixed32".to_owned(),
            8 => "bool".to_owned(),
            9 => "string".to_owned(),
            10 => "group".to_owned(),
            11 => "message".to_owned(),
            12 => "bytes".to_owned(),
            13 => "uint32".to_owned(),
            14 => "enum".to_owned(),
            15 => "sfixed32".to_owned(),
            16 => "sfixed64".to_owned(),
            17 => "sint32".to_owned(),
            18 => "sint64".to_owned(),
            _ => "double".to_owned(),
        }
    };
    format!(
        "{label}{kind} {} = {}",
        named(&field.name),
        field.number.unwrap_or(0)
    )
}

/// Перечисление.
fn render_enum(text: &mut String, enumeration: &EnumDescriptorProto, depth: usize) {
    let indent = "    ".repeat(depth);
    let _ = writeln!(text, "\n{indent}enum {} {{", named(&enumeration.name));
    for value in &enumeration.value {
        let _ = writeln!(
            text,
            "{indent}    {} = {};",
            named(&value.name),
            value.number.unwrap_or(0)
        );
    }
    let _ = writeln!(text, "{indent}}}");
}

/// Имя из необязательного поля дескриптора.
fn named(value: &::core::option::Option<String>) -> &str {
    value.as_deref().unwrap_or("")
}

/// Имя типа без ведущей точки и пакета.
fn local_name(name: &str) -> String {
    name.trim_start_matches('.').to_owned()
}
