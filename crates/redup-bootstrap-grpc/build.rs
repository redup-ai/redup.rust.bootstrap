//! Кодогенерация контрактов gRPC и сведений о методах служб.
//!
//! Из proto-файлов строятся сообщения, клиенты и серверы tonic, набор дескрипторов для отражения
//! и таблица методов каждой службы: полный путь и вид вызова. Набор дескрипторов читается сразу
//! после генерации — по нему же пишется таблица, поэтому прото-файлы разбираются один раз.

#![allow(clippy::expect_used)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use prost::Message as _;
use prost_types::{FileDescriptorSet, MethodDescriptorProto, ServiceDescriptorProto};

/// Пакеты, из которых этот крейт генерирует контракты.
const PACKAGES: [&str; 2] = ["redup.bootstrap.v1", "grpc.health.v1"];

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("the crate directory"));
    let proto = root.join("proto");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("the output directory"));
    let descriptor = out.join("contracts.bin");
    let files = [
        proto.join("redup/bootstrap/v1/info.proto"),
        proto.join("redup/bootstrap/v1/control.proto"),
        proto.join("redup/bootstrap/v1/metrics.proto"),
        proto.join("grpc/health/v1/health.proto"),
    ];
    let protoc = protoc_bin_vendored::protoc_bin_path().expect("the vendored protoc");
    let include = protoc_bin_vendored::include_path().expect("the protoc includes");
    let mut config = prost_build::Config::new();
    config.protoc_executable(protoc);
    tonic_prost_build::configure()
        .build_client(true)
        .build_server(true)
        // Методы без реализации отвечают UNIMPLEMENTED, а не требуют заглушки от автора.
        .generate_default_stubs(true)
        .file_descriptor_set_path(&descriptor)
        .compile_with_config(config, &files, &[proto.clone(), include])
        .expect("the contracts are generated");
    let set = read_descriptor(&descriptor);
    write_services(&out.join("services.rs"), &set);
    println!("cargo:rerun-if-changed={}", proto.display());
}

/// Читает набор дескрипторов, записанный генератором.
fn read_descriptor(path: &Path) -> FileDescriptorSet {
    let bytes = std::fs::read(path).expect("the descriptor set is written");
    FileDescriptorSet::decode(bytes.as_slice()).expect("the descriptor set is valid")
}

/// Пишет таблицу методов и настройку сжатия для серверов каждой службы.
fn write_services(path: &Path, set: &FileDescriptorSet) {
    let mut text = String::new();
    text.push_str("// Таблица методов служб: полные пути и вид вызова.\n");
    text.push_str("// Файл создан сборкой из набора дескрипторов.\n\n");
    for file in &set.file {
        let Some(package) = &file.package else {
            continue;
        };
        if !PACKAGES.contains(&package.as_str()) {
            continue;
        }
        for service in &file.service {
            write_service(&mut text, package, service);
        }
    }
    std::fs::write(path, text).expect("the method table is written");
}

/// Пишет реализацию [`GrpcService`] для сервера службы `service`.
fn write_service(text: &mut String, package: &str, service: &ServiceDescriptorProto) {
    let name = service.name();
    let module = format!("{}_server", snake_case(name));
    let server = format!("{name}Server");
    let path = format!(
        "crate::contracts::{}::{module}::{server}",
        package.replace('.', "::")
    );
    let _ = writeln!(
        text,
        "impl<T> crate::GrpcService for {path}<T>\nwhere\n    T: Send + Sync + 'static,\n{{\n    const METHODS: &'static [crate::Method] = &["
    );
    for method in &service.method {
        let _ = writeln!(
            text,
            "        crate::Method::new(\"/{package}.{name}/{}\", crate::CallKind::{}),",
            method.name(),
            kind(method)
        );
    }
    text.push_str("    ];\n\n");
    text.push_str(
        "    fn configure(self, compression: &crate::CompressionSettings) -> Self {\n\
         \x20       let server = self;\n\
         \x20       let server = if compression.accept_gzip {\n\
         \x20           server\n\
         \x20               .accept_compressed(tonic::codec::CompressionEncoding::Gzip)\n\
         \x20               .accept_compressed(tonic::codec::CompressionEncoding::Deflate)\n\
         \x20       } else {\n\
         \x20           server\n\
         \x20       };\n\
         \x20       if compression.send_gzip {\n\
         \x20           server.send_compressed(tonic::codec::CompressionEncoding::Gzip)\n\
         \x20       } else {\n\
         \x20           server\n\
         \x20       }\n\
         \x20   }\n}\n\n",
    );
}

/// Вид вызова по признакам потоков запроса и ответа.
fn kind(method: &MethodDescriptorProto) -> &'static str {
    match (
        method.client_streaming.unwrap_or(false),
        method.server_streaming.unwrap_or(false),
    ) {
        (false, false) => "Unary",
        (false, true) => "ServerStreaming",
        (true, false) => "ClientStreaming",
        (true, true) => "BidiStreaming",
    }
}

/// Имя в `snake_case`: `Health` → `health`, `DumpRequests` → `dump_requests`.
fn snake_case(name: &str) -> String {
    let mut value = String::with_capacity(name.len() + 4);
    for (index, character) in name.chars().enumerate() {
        if character.is_ascii_uppercase() {
            if index > 0 {
                value.push('_');
            }
            value.push(character.to_ascii_lowercase());
        } else {
            value.push(character);
        }
    }
    value
}
