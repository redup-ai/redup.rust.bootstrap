//! Реализации `CompressionClient` для клиентов пакета: настройки сжатия платформы.

use std::fmt::Write as _;

use crate::generate::OutputPaths;
use crate::names::{client_module, upper_camel};
use crate::scan::PackageDecl;

/// Пишет реализации `CompressionClient` для клиентов служб пакета.
///
/// Реализация — для конкретного клиента над `tonic::transport::Channel`: именно такой клиент
/// строит фабрика, а общие границы tonic для `T` повторять не нужно.
pub(crate) fn render(paths: &OutputPaths<'_>, package: &PackageDecl<'_>) -> String {
    let krate = super::services::trait_crate(paths.grpc_crate);
    let mut text = String::new();
    text.push_str(
        "// Реализации `CompressionClient`: настройки сжатия платформы для клиентов пакета.\n",
    );
    text.push_str("// Файл создан сборкой из proto-файлов; правки будут потеряны.\n\n");
    for service in &package.services {
        let _ = writeln!(
            text,
            "impl {krate}::CompressionClient for {}::{}Client<tonic::transport::Channel> {{\n\
             \x20   fn configure(self, compression: &{krate}::CompressionSettings) -> Self {{\n\
             \x20       let client = if compression.accept_gzip {{\n\
             \x20           self.accept_compressed(tonic::codec::CompressionEncoding::Gzip)\n\
             \x20               .accept_compressed(tonic::codec::CompressionEncoding::Deflate)\n\
             \x20       }} else {{\n\
             \x20           self\n\
             \x20       }};\n\
             \x20       if compression.send_gzip {{\n\
             \x20           client.send_compressed(tonic::codec::CompressionEncoding::Gzip)\n\
             \x20       }} else {{\n\
             \x20           client\n\
             \x20       }}\n\
             \x20   }}\n}}\n\n",
            client_module(&service.name),
            upper_camel(&service.name)
        );
    }
    text
}
