//! Реализация `GrpcService` для серверов пакета: таблица методов, дескрипторы и сжатие.

use std::fmt::Write as _;

use prost_types::MethodDescriptorProto;

use crate::generate::OutputPaths;
use crate::names::upper_camel;
use crate::scan::PackageDecl;

/// Пишет реализации `GrpcService` для служб пакета.
pub(crate) fn render(paths: &OutputPaths<'_>, package: &PackageDecl<'_>) -> String {
    let krate = trait_crate(paths.grpc_crate);
    let mut text = String::new();
    text.push_str("// Таблица методов служб и настройка сжатия.\n");
    text.push_str("// Файл создан сборкой из proto-файлов; правки будут потеряны.\n\n");
    let _ = writeln!(
        text,
        "/// Набор дескрипторов контрактов — для отражения gRPC.\npub const DESCRIPTORS: &'static [u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{}\"));\n",
        paths.descriptor_name
    );
    for service in &package.services {
        let server = format!(
            "{}::{}Server",
            crate::names::service_module(&service.name),
            upper_camel(&service.name)
        );
        let _ = writeln!(
            text,
            "impl<T> {krate}::GrpcService for {server}<T>\nwhere\n    T: Send + Sync + 'static,\n{{"
        );
        let _ = writeln!(text, "    const METHODS: &'static [{krate}::Method] = &[");
        for method in &service.methods {
            let _ = writeln!(
                text,
                "        {krate}::Method::new(\n            \"{}\",\n            {krate}::CallKind::{},\n        ),",
                method.path,
                kind(method.proto),
            );
        }
        text.push_str("    ];\n\n");
        text.push_str("    const DESCRIPTORS: &'static [u8] = self::DESCRIPTORS;\n\n");
        let _ = writeln!(
            text,
            "    fn configure(self, compression: &{krate}::CompressionSettings) -> Self {{\n\
             \x20       let server = if compression.accept_gzip {{\n\
             \x20           self.accept_compressed(tonic::codec::CompressionEncoding::Gzip)\n\
             \x20               .accept_compressed(tonic::codec::CompressionEncoding::Deflate)\n\
             \x20       }} else {{\n\
             \x20           self\n\
             \x20       }};\n\
             \x20       if compression.send_gzip {{\n\
             \x20           server.send_compressed(tonic::codec::CompressionEncoding::Gzip)\n\
             \x20       }} else {{\n\
             \x20           server\n\
             \x20       }}\n\
             \x20   }}\n}}\n\n"
        );
    }
    text
}

/// Вид вызова по признакам потоков.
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

/// Путь к трейту `GrpcService`: внешний крейт — с `::`, свой — как записан.
fn trait_crate(configured: &str) -> String {
    let path = configured.trim();
    if path.starts_with("crate")
        || path.starts_with("self")
        || path.starts_with("super")
        || path.starts_with("::")
    {
        path.to_owned()
    } else {
        format!("::{path}")
    }
}
