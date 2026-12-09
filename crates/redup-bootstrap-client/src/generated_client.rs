//! Клиент сгенерированного контракта поверх фабрики: канал, сжатие по порогу и общие части
//! вызова.
//!
//! Сгенерированный tonic-клиент создаётся замыканием сборки; фабрика добавляет к нему настройки
//! канала, выбор сжатия по размеру сообщения, крайний срок, корреляцию, трассировку и учёт
//! исходящей нагрузки.

use std::future::Future;
use std::sync::Arc;

use redup_bootstrap_grpc::{CallContext, CompressionClient, CompressionSettings};
use redup_primitives::Address;
use tonic::transport::Channel;
use tonic::{Request, Response, Status};

use crate::error::ClientError;
use crate::factory::{Calls, Settings};
use crate::stream::GuardedStream;

/// Клиент сгенерированного контракта, собранный фабрикой.
///
/// Клиент хранит два экземпляра сгенерированного типа: без сжатия запросов и со сжатием. Выбор
/// делается на каждый вызов по размеру сообщения и порогу `grpc.compressionThreshold`.
pub struct GeneratedClient<C> {
    calls: Calls,
    plain: C,
    compressed: Option<C>,
    settings: Arc<Settings>,
}

impl crate::ClientFactory {
    /// Создаёт клиента сгенерированного контракта к адресу `address`.
    ///
    /// Замыкание `build` получает канал фабрики и возвращает готовый сгенерированный клиент;
    /// в нём же задаются пределы сообщений и кодировки сжатия. Для клиентов, сгенерированных
    /// stubgen, есть [`Self::generated_configured`]: там сжатие настраивает фабрика.
    pub fn generated<C>(
        &self,
        address: &Address,
        build: impl Fn(Channel) -> C,
    ) -> Result<GeneratedClient<C>, ClientError> {
        let channel = self.channel(address)?;
        let settings = Arc::clone(&self.calls.settings);
        let plain = build(channel.clone());
        let compressed = settings
            .compression
            .client_requests()
            .then(|| build(channel));
        Ok(GeneratedClient {
            calls: self.calls.clone(),
            plain,
            compressed,
            settings,
        })
    }

    /// Создаёт клиента сгенерированного контракта и применяет настройки сжатия.
    ///
    /// Настройки принимаемых и отправляемых кодировок применяет фабрика через
    /// [`CompressionClient`]: клиент, сгенерированный stubgen, всегда принимает gzip, а
    /// сжимает запросы только отдельный экземпляр, когда режим `grpc.compression` это
    /// разрешает. Замыкание `build` отвечает лишь за сборку клиента и пределы сообщений,
    /// поэтому забыть `accept_compressed` нельзя.
    pub fn generated_configured<C>(
        &self,
        address: &Address,
        build: impl Fn(Channel) -> C,
    ) -> Result<GeneratedClient<C>, ClientError>
    where
        C: CompressionClient,
    {
        let channel = self.channel(address)?;
        let settings = Arc::clone(&self.calls.settings);
        // Принимать gzip клиент обязан всегда: сосед может сжимать ответы по своей настройке.
        let receiving = CompressionSettings {
            accept_gzip: true,
            send_gzip: false,
        };
        let sending = CompressionSettings {
            accept_gzip: true,
            send_gzip: true,
        };
        let plain = build(channel.clone()).configure(&receiving);
        let compressed = settings
            .compression
            .client_requests()
            .then(|| build(channel).configure(&sending));
        Ok(GeneratedClient {
            calls: self.calls.clone(),
            plain,
            compressed,
            settings,
        })
    }
}

impl<C: Clone> GeneratedClient<C> {
    /// Клиент без сжатия запросов: для потоков и вызовов, где сжатие не окупается.
    pub fn plain(&self) -> C {
        self.plain.clone()
    }

    /// Клиент для сообщения размером `size`: сжатый, если режим и порог это разрешают.
    pub fn for_message(&self, size: usize) -> C {
        let threshold = usize::try_from(self.settings.compression_threshold).unwrap_or(usize::MAX);
        match &self.compressed {
            Some(client) if size >= threshold => client.clone(),
            _ => self.plain.clone(),
        }
    }

    /// Одиночный вызов: крайний срок, заголовки, трассировка, учёт нагрузки и запись неудачи.
    ///
    /// Размер запроса считается по protobuf-кодировке и решает, сжимать ли вызов.
    pub async fn unary<Req, Resp, F, Fut>(
        &self,
        method: &'static str,
        context: &CallContext,
        request: Request<Req>,
        call: F,
    ) -> Result<Response<Resp>, ClientError>
    where
        Req: prost::Message,
        F: FnOnce(C, Request<Req>) -> Fut,
        Fut: Future<Output = Result<Response<Resp>, Status>>,
    {
        let size = request.get_ref().encoded_len();
        let (request, timeout, trace) = self.calls.prepare(request, context, false);
        let inner = self.for_message(size);
        let future = call(inner, request);
        self.calls
            .unary(method, context, timeout, trace, future)
            .await
    }

    /// Открытие потока: крайний срок, заголовки, трассировка, учёт нагрузки и запись неудачи.
    ///
    /// Потоки идут без сжатия запросов: сжатие потока задаётся на весь вызов и решается не по
    /// размеру одного сообщения.
    pub async fn streaming<Req, S, F, Fut>(
        &self,
        method: &'static str,
        context: &CallContext,
        request: Request<Req>,
        call: F,
    ) -> Result<GuardedStream<tonic::Streaming<S>>, ClientError>
    where
        F: FnOnce(C, Request<Req>) -> Fut,
        Fut: Future<Output = Result<Response<tonic::Streaming<S>>, Status>>,
    {
        let (request, timeout, trace) = self.calls.prepare(request, context, true);
        let inner = self.plain();
        let future = call(inner, request);
        self.calls
            .streaming(method, context, timeout, trace, future)
            .await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU8, Ordering};

    use redup_bootstrap_grpc::{CompressionClient, CompressionSettings};
    use redup_primitives::Address;

    use super::GeneratedClient;
    use crate::load::NoLoad;
    use crate::{ClientFactory, Settings};

    #[derive(Clone)]
    struct Fake {
        kind: u8,
    }

    fn factory(compression: redup_bootstrap_grpc::CompressionMode) -> ClientFactory {
        ClientFactory::new(
            Settings {
                compression,
                ..Settings::default()
            },
            Arc::new(NoLoad),
        )
    }

    fn client(factory: &ClientFactory) -> GeneratedClient<Fake> {
        let address = Address::parse("127.0.0.1:4200").expect("the address");
        let builds = AtomicU8::new(0);
        factory
            .generated(&address, |_channel| Fake {
                kind: builds.fetch_add(1, Ordering::SeqCst),
            })
            .expect("the generated client")
    }

    #[tokio::test]
    async fn a_large_message_uses_the_compressed_client() {
        let factory = factory(redup_bootstrap_grpc::CompressionMode::ClientRequests);
        let generated = client(&factory);
        assert_eq!(generated.for_message(0).kind, 0);
        assert_eq!(generated.for_message(1023).kind, 0);
        assert_eq!(generated.for_message(1024).kind, 1);
        assert_eq!(generated.plain().kind, 0);
    }

    #[tokio::test]
    async fn compression_off_keeps_the_plain_client() {
        let factory = factory(redup_bootstrap_grpc::CompressionMode::None);
        let generated = client(&factory);
        assert_eq!(generated.for_message(1_000_000).kind, 0);
        assert_eq!(generated.plain().kind, 0);
    }

    #[derive(Clone, Default)]
    struct Configured {
        accept_gzip: bool,
        send_gzip: bool,
    }

    impl CompressionClient for Configured {
        fn configure(mut self, compression: &CompressionSettings) -> Self {
            self.accept_gzip = compression.accept_gzip;
            self.send_gzip = compression.send_gzip;
            self
        }
    }

    fn configured(factory: &ClientFactory) -> GeneratedClient<Configured> {
        let address = Address::parse("127.0.0.1:4200").expect("the address");
        factory
            .generated_configured(&address, |_channel| Configured::default())
            .expect("the configured client")
    }

    #[tokio::test]
    async fn the_configured_client_accepts_gzip_and_sends_by_mode() {
        let factory = factory(redup_bootstrap_grpc::CompressionMode::ClientRequests);
        let generated = configured(&factory);
        let plain = generated.plain();
        assert!(plain.accept_gzip);
        assert!(!plain.send_gzip);
        let compressed = generated.for_message(1_000_000);
        assert!(compressed.accept_gzip);
        assert!(compressed.send_gzip);
    }

    #[tokio::test]
    async fn compression_off_configures_an_accepting_client_only() {
        let factory = factory(redup_bootstrap_grpc::CompressionMode::None);
        let generated = configured(&factory);
        for message in [0, 1_000_000] {
            let client = generated.for_message(message);
            assert!(client.accept_gzip);
            assert!(!client.send_gzip);
        }
    }
}
