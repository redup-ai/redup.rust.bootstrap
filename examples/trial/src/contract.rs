//! Контракт эталонной службы и её gRPC-служба.

use std::pin::Pin;

use futures_core::Stream;
use redup_bootstrap::client::{ClientError, ClientFactory};
use redup_bootstrap::grpc::{
    CHAIN_LEVEL_HEADER, CORRELATION_HEADER, CallContext, CompressionSettings, GrpcService, Method,
    TRACEPARENT_HEADER,
};
use redup_primitives::Address;
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Request, Response, Status};

pub mod generated {
    #![allow(missing_docs, unreachable_pub, clippy::all)]
    include!(concat!(env!("OUT_DIR"), "/trial.v1.rs"));
}

/// Набор дескрипторов контракта — для отражения gRPC.
pub const DESCRIPTORS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/trial.bin"));

/// Реализация эталонной службы.
pub struct TrialService {
    clients: ClientFactory,
}

impl TrialService {
    /// Служба, вызывающая соседей через фабрику `clients`.
    pub fn new(clients: ClientFactory) -> Self {
        Self { clients }
    }
}

#[tonic::async_trait]
impl generated::trial_server::Trial for TrialService {
    type CountDownStream =
        Pin<Box<dyn Stream<Item = Result<generated::TrialMessage, Status>> + Send>>;

    async fn uni_calling(
        &self,
        request: Request<generated::TrialMessage>,
    ) -> Result<Response<generated::TrialMessage>, Status> {
        let context = request
            .extensions()
            .get::<redup_bootstrap::grpc::CallContext>()
            .cloned();
        let message = request.into_inner();
        if message.delay_ms > 0 {
            let delay = std::time::Duration::from_millis(u64::from(message.delay_ms));
            match context {
                Some(context) => {
                    let token = context.token();
                    tokio::select! {
                        _ = token.cancelled() => {
                            return Err(Status::cancelled("the call deadline is exceeded"));
                        }
                        _ = tokio::time::sleep(delay) => {}
                    }
                }
                None => tokio::time::sleep(delay).await,
            }
        }
        if message.fail_public {
            return Err(redup_bootstrap::grpc::Error::public(
                tonic::Code::NotFound,
                "TRIAL_MISSING",
                "the trial item is missing",
            )
            .into());
        }
        if message.fail_internal {
            return Err(
                redup_bootstrap::grpc::Error::internal("the trial source is broken").into(),
            );
        }
        Ok(Response::new(message))
    }

    async fn count_down(
        &self,
        request: Request<generated::CountDownRequest>,
    ) -> Result<Response<Self::CountDownStream>, Status> {
        let request = request.into_inner();
        let (sender, receiver) = tokio::sync::mpsc::channel(16);
        tokio::spawn(async move {
            for index in 0..request.count {
                let number = request.from.saturating_add(index).to_string();
                if sender
                    .send(Ok(generated::TrialMessage {
                        payload: number.into_bytes(),
                        delay_ms: 0,
                        fail_public: false,
                        fail_internal: false,
                    }))
                    .await
                    .is_err()
                {
                    return;
                }
            }
        });
        Ok(Response::new(Box::pin(ReceiverStream::new(receiver))))
    }

    async fn fail(
        &self,
        request: Request<generated::TrialMessage>,
    ) -> Result<Response<generated::TrialMessage>, Status> {
        self.uni_calling(request).await
    }

    async fn proxy(
        &self,
        request: Request<generated::ProxyRequest>,
    ) -> Result<Response<generated::TrialMessage>, Status> {
        let context = request
            .extensions()
            .get::<CallContext>()
            .cloned()
            .ok_or_else(|| Status::internal("the call context is absent"))?;
        let message = request.into_inner();
        let address = Address::parse(&message.address)
            .map_err(|error| Status::invalid_argument(error.to_string()))?;
        let channel = self
            .clients
            .channel(&address)
            .map_err(|error: ClientError| error.into_error())?;
        let mut client = generated::trial_client::TrialClient::new(channel);
        let mut outgoing = Request::new(generated::TrialMessage {
            payload: message.payload,
            delay_ms: 0,
            fail_public: message.fail_public,
            fail_internal: message.fail_internal,
        });
        let metadata = outgoing.metadata_mut();
        if let Ok(value) = context.correlation_id().parse() {
            metadata.insert(
                tonic::metadata::MetadataKey::from_static(CORRELATION_HEADER),
                value,
            );
        }
        if let Ok(value) = context.outgoing_chain_level().to_string().parse() {
            metadata.insert(
                tonic::metadata::MetadataKey::from_static(CHAIN_LEVEL_HEADER),
                value,
            );
        }
        if let Ok(value) = context.trace().traceparent().parse() {
            metadata.insert(
                tonic::metadata::MetadataKey::from_static(TRACEPARENT_HEADER),
                value,
            );
        }
        client
            .uni_calling(outgoing)
            .await
            .map_err(|status| ClientError::from(status).into_error().into())
    }
}

impl<T> GrpcService for generated::trial_server::TrialServer<T>
where
    T: Send + Sync + 'static,
{
    const METHODS: &'static [Method] = &[
        Method::new(
            "/trial.v1.Trial/UniCalling",
            redup_bootstrap::grpc::CallKind::Unary,
        ),
        Method::new(
            "/trial.v1.Trial/CountDown",
            redup_bootstrap::grpc::CallKind::ServerStreaming,
        ),
        Method::new(
            "/trial.v1.Trial/Fail",
            redup_bootstrap::grpc::CallKind::Unary,
        ),
        Method::new(
            "/trial.v1.Trial/Proxy",
            redup_bootstrap::grpc::CallKind::Unary,
        ),
    ];

    fn configure(self, compression: &CompressionSettings) -> Self {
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
