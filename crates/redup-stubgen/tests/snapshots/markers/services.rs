// Таблица методов служб и настройка сжатия.
// Файл создан сборкой из proto-файлов; правки будут потеряны.

/// Набор дескрипторов контрактов — для отражения gRPC.
pub const DESCRIPTORS: &'static [u8] = include_bytes!(concat!(env!("OUT_DIR"), "/contracts.bin"));

impl<T> ::redup_bootstrap_grpc::GrpcService for stub_service_server::StubServiceServer<T>
where
    T: Send + Sync + 'static,
{
    const METHODS: &'static [::redup_bootstrap_grpc::Method] = &[
        ::redup_bootstrap_grpc::Method::new(
            "/stubgen.markers.v1.StubService/Get",
            ::redup_bootstrap_grpc::CallKind::Unary,
        ),
        ::redup_bootstrap_grpc::Method::new(
            "/stubgen.markers.v1.StubService/List",
            ::redup_bootstrap_grpc::CallKind::Unary,
        ),
        ::redup_bootstrap_grpc::Method::new(
            "/stubgen.markers.v1.StubService/Services",
            ::redup_bootstrap_grpc::CallKind::Unary,
        ),
        ::redup_bootstrap_grpc::Method::new(
            "/stubgen.markers.v1.StubService/Watch",
            ::redup_bootstrap_grpc::CallKind::ServerStreaming,
        ),
        ::redup_bootstrap_grpc::Method::new(
            "/stubgen.markers.v1.StubService/Ping",
            ::redup_bootstrap_grpc::CallKind::Unary,
        ),
        ::redup_bootstrap_grpc::Method::new(
            "/stubgen.markers.v1.StubService/Probe",
            ::redup_bootstrap_grpc::CallKind::Unary,
        ),
        ::redup_bootstrap_grpc::Method::new(
            "/stubgen.markers.v1.StubService/Delete",
            ::redup_bootstrap_grpc::CallKind::Unary,
        ),
    ];

    const DESCRIPTORS: &'static [u8] = self::DESCRIPTORS;

    fn configure(self, compression: &::redup_bootstrap_grpc::CompressionSettings) -> Self {
        let server = if compression.accept_gzip {
            self.accept_compressed(tonic::codec::CompressionEncoding::Gzip)
                .accept_compressed(tonic::codec::CompressionEncoding::Deflate)
        } else {
            self
        };
        if compression.send_gzip {
            server.send_compressed(tonic::codec::CompressionEncoding::Gzip)
        } else {
            server
        }
    }
}


