//! Контракт эталонной службы и её gRPC-служба.

use std::sync::Arc;

use redup_bootstrap::client::{ClientError, ClientFactory};
use redup_bootstrap::grpc::{
    CHAIN_LEVEL_HEADER, CORRELATION_HEADER, CallContext, TRACEPARENT_HEADER,
};
use redup_bootstrap_auth::{ExpiredPrincipal, Principal};
use redup_bootstrap_sql::SqlModule;
use redup_primitives::Address;
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Request, Response, Status};

pub mod generated {
    #![allow(missing_docs, unreachable_pub, clippy::all, non_upper_case_globals)]
    include!(concat!(env!("OUT_DIR"), "/contracts.rs"));
}

/// Идентичность вызова из расширений запроса: принципал, просроченный принципал и сырой токен.
fn identity<T>(request: &Request<T>) -> generated::ProbeIdentityReply {
    let (subject, issuer, token_length) = request.extensions().get::<Principal>().map_or_else(
        || (String::new(), String::new(), 0),
        |principal| {
            (
                principal.subject().to_owned(),
                principal.issuer().to_owned(),
                u32::try_from(principal.raw_token().len()).unwrap_or(u32::MAX),
            )
        },
    );
    let expired_subject = request
        .extensions()
        .get::<ExpiredPrincipal>()
        .map_or_else(String::new, |expired| {
            expired.principal().subject().to_owned()
        });
    generated::ProbeIdentityReply {
        subject,
        issuer,
        expired_subject,
        token_length,
    }
}

/// Ошибка запроса к базе на внутренней границе.
fn database_error(error: sqlx::Error) -> Status {
    redup_bootstrap::grpc::Error::internal(std::io::Error::other(format!(
        "the database query failed: {error}"
    )))
    .into()
}

/// Реализация эталонной службы.
pub struct TrialService {
    clients: ClientFactory,
    database: Option<Arc<SqlModule>>,
}

impl TrialService {
    /// Служба, вызывающая соседей через фабрику `clients`; база необязательна.
    pub fn new(clients: ClientFactory, database: Option<Arc<SqlModule>>) -> Self {
        Self { clients, database }
    }
}

#[tonic::async_trait]
impl generated::trial_server::Trial for TrialService {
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
    ) -> Result<Response<tonic::codegen::BoxStream<generated::TrialMessage>>, Status> {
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
                        color: 0,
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

    async fn probe_hash(
        &self,
        request: Request<generated::ProbeHashRequest>,
    ) -> Result<Response<generated::ProbeHashReply>, Status> {
        let value = request
            .into_inner()
            .value_hash()
            .map_err(|error| Status::invalid_argument(error.to_string()))?;
        Ok(Response::new(generated::ProbeHashReply {
            value: value.to_string(),
        }))
    }

    async fn probe_id(
        &self,
        request: Request<generated::ProbeIdRequest>,
    ) -> Result<Response<generated::ProbeIdReply>, Status> {
        let value = request
            .into_inner()
            .value_uuid()
            .map_err(|error| Status::invalid_argument(error.to_string()))?
            .ok_or_else(|| Status::invalid_argument("the identifier is empty"))?;
        Ok(Response::new(generated::ProbeIdReply {
            value: value.to_string(),
        }))
    }

    async fn echo_blob(
        &self,
        request: Request<generated::EchoBlobRequest>,
    ) -> Result<Response<generated::EchoBlobReply>, Status> {
        let blob = request.into_inner().blob.unwrap_or_default();
        let hash = blob
            .hash_hash()
            .map_err(|error| Status::invalid_argument(error.to_string()))?;
        let parent = blob
            .parent_hash()
            .map_err(|error| Status::invalid_argument(error.to_string()))?;
        let parts = blob
            .parts_hashes()
            .map_err(|error| Status::invalid_argument(error.to_string()))?;
        let parent = parent.map_or_else(|| "none".to_owned(), |value| value.to_string());
        let parts: Vec<String> = parts.iter().map(ToString::to_string).collect();
        Ok(Response::new(generated::EchoBlobReply {
            text: format!(
                "hash={hash};parent={parent};parts={};size={}",
                parts.join(","),
                blob.size
            ),
        }))
    }

    async fn probe_identity(
        &self,
        request: Request<generated::ProbeIdentityRequest>,
    ) -> Result<Response<generated::ProbeIdentityReply>, Status> {
        Ok(Response::new(identity(&request)))
    }

    async fn step_up_probe(
        &self,
        request: Request<generated::ProbeIdentityRequest>,
    ) -> Result<Response<generated::ProbeIdentityReply>, Status> {
        Ok(Response::new(identity(&request)))
    }

    async fn db_info(
        &self,
        _request: Request<generated::DbInfoRequest>,
    ) -> Result<Response<generated::DbInfoReply>, Status> {
        let Some(sql) = &self.database else {
            return Err(Status::failed_precondition(
                "the database is not configured",
            ));
        };
        let pool = sql.pool();
        let database: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(pool)
            .await
            .map_err(database_error)?;
        let schema: Option<String> = sqlx::query_scalar("SELECT current_schema()")
            .fetch_one(pool)
            .await
            .map_err(database_error)?;
        let notes: i64 = sqlx::query_scalar("SELECT count(*) FROM notes")
            .fetch_one(pool)
            .await
            .map_err(database_error)?;
        let migrations: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations")
            .fetch_one(pool)
            .await
            .map_err(database_error)?;
        Ok(Response::new(generated::DbInfoReply {
            database,
            schema: schema.unwrap_or_default(),
            notes,
            migrations,
        }))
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
            color: 0,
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
