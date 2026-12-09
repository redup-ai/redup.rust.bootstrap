//! Реализация `GrpcService` для серверов пакета: таблица методов, дескрипторы, сжатие и пределы
//! сообщений.

use std::fmt::Write as _;

use prost_types::MethodDescriptorProto;

use crate::generate::OutputPaths;
use crate::markers::Marker;
use crate::names::upper_camel;
use crate::scan::PackageDecl;

/// Пишет реализации `GrpcService` для служб пакета.
pub(crate) fn render(
    paths: &OutputPaths<'_>,
    package: &PackageDecl<'_>,
    routes: &crate::routes::RouteTable,
    openapi: bool,
) -> String {
    let krate = trait_crate(paths.grpc_crate);
    let mut text = String::new();
    text.push_str("// Таблица методов служб, настройка сжатия и пределы сообщений.\n");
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
        let markers: Vec<(&str, &str)> = service
            .methods
            .iter()
            .flat_map(|method| {
                method
                    .auth
                    .iter()
                    .filter_map(|marker| auth_kind(marker).map(|kind| (method.path.as_str(), kind)))
            })
            .collect();
        if !markers.is_empty() {
            text.push_str("    const AUTH: &'static [::redup_stubgen_runtime::AuthMarker] = &[\n");
            for (path, kind) in markers {
                let _ = writeln!(
                    text,
                    "        ::redup_stubgen_runtime::AuthMarker {{\n            method: \"{path}\",\n            kind: ::redup_stubgen_runtime::AuthKind::{kind},\n        }},"
                );
            }
            text.push_str("    ];\n\n");
        }
        let service_routes: Vec<&crate::routes::RouteDecl> = service
            .methods
            .iter()
            .filter_map(|method| routes.by_grpc.get(&method.path))
            .flatten()
            .collect();
        if !service_routes.is_empty() {
            let _ = writeln!(text, "    const ROUTES: &'static [{krate}::HttpRoute] = &[");
            for route in service_routes {
                let _ = writeln!(
                    text,
                    "        {krate}::HttpRoute::new(\n            \"{}\",\n            \"{}\",\n            \"{}\",\n            \"{}\",\n            \"{}\",\n            \"{}\",\n        ),",
                    route.method,
                    route.template,
                    route.grpc_path,
                    route.body,
                    route.request,
                    route.response,
                );
            }
            text.push_str("    ];\n\n");
        }
        if openapi {
            let _ = writeln!(
                text,
                "    const OPENAPI: &'static [{krate}::OpenApiDocument] = &[\n\
                 \x20       {krate}::OpenApiDocument::new(\n\
                 \x20           \"{}\",\n\
                 \x20           include_str!(concat!(env!(\"OUT_DIR\"), \"/{}.openapi.json\")),\n\
                 \x20       ),\n\
                 \x20   ];\n",
                package.name, package.name
            );
        }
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
             \x20   }}\n\
             \x20   fn configure_limits(self, limits: &{krate}::MessageLimits) -> Self {{\n\
             \x20       self.max_decoding_message_size(limits.max_receive_message_size())\n\
             \x20           .max_encoding_message_size(limits.max_send_message_size())\n\
             \x20   }}\n}}\n\n"
        );
    }
    text
}

/// Вид маркера аутентификации в манифесте; прочие маркеры к Auth не относятся.
fn auth_kind(marker: &Marker) -> Option<&'static str> {
    match marker {
        Marker::Anonymous => Some("Anonymous"),
        Marker::OptionalAuth => Some("Optional"),
        Marker::StepUp => Some("StepUp"),
        _ => None,
    }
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
pub(crate) fn trait_crate(configured: &str) -> String {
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
