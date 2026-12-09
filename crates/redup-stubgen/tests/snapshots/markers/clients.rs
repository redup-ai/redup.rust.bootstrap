// Реализации `CompressionClient`: настройки сжатия платформы для клиентов пакета.
// Файл создан сборкой из proto-файлов; правки будут потеряны.

impl ::redup_bootstrap_grpc::CompressionClient for stub_service_client::StubServiceClient<tonic::transport::Channel> {
    fn configure(self, compression: &::redup_bootstrap_grpc::CompressionSettings) -> Self {
        let client = if compression.accept_gzip {
            self.accept_compressed(tonic::codec::CompressionEncoding::Gzip)
                .accept_compressed(tonic::codec::CompressionEncoding::Deflate)
        } else {
            self
        };
        if compression.send_gzip {
            client.send_compressed(tonic::codec::CompressionEncoding::Gzip)
        } else {
            client
        }
    }
}


