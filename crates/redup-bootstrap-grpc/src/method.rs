//! Сведения о методе службы: полный путь и вид вызова.

/// Вид вызова gRPC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CallKind {
    /// Один запрос — один ответ.
    Unary,
    /// Один запрос — поток ответов.
    ServerStreaming,
    /// Поток запросов — один ответ.
    ClientStreaming,
    /// Поток запросов — поток ответов.
    BidiStreaming,
}

impl CallKind {
    /// Имя вида в метрике `grpc_server_started_total`: `unary`, `server_stream`,
    /// `client_stream`, `bidi_stream`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Unary => "unary",
            Self::ServerStreaming => "server_stream",
            Self::ClientStreaming => "client_stream",
            Self::BidiStreaming => "bidi_stream",
        }
    }
}

/// Метод службы: полный путь `/пакет.Служба/Метод` и вид вызова.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Method {
    path: &'static str,
    kind: CallKind,
}

impl Method {
    /// Метод с путём `path` и видом `kind`.
    pub const fn new(path: &'static str, kind: CallKind) -> Self {
        Self { path, kind }
    }

    /// Полный путь метода, совпадающий с путём HTTP/2.
    pub const fn path(self) -> &'static str {
        self.path
    }

    /// Вид вызова.
    pub const fn kind(self) -> CallKind {
        self.kind
    }
}

/// Служба, которую можно привязать к серверу платформы: её имя, методы и настройка сжатия.
///
/// Реализацию пишет кодогенерация: для контрактов платформы — сборка этого крейта, для контрактов
/// службы — помощник сборки. Поэтому автору службы не нужно помнить ни о таблице методов, ни о
/// сжатии: [`crate::Binder::bind_for`] получает всё готовым.
pub trait GrpcService: tonic::server::NamedService + Clone + Send + Sync + 'static {
    /// Методы службы в порядке объявления в контракте.
    const METHODS: &'static [Method];

    /// Набор дескрипторов контрактов службы — для отражения gRPC.
    ///
    /// Пусто — служба не публикует свои proto-файлы. Набор регистрируется при привязке;
    /// одинаковые наборы разных служб одного пакета учитываются один раз.
    const DESCRIPTORS: &'static [u8] = &[];

    /// HTTP-маршруты методов службы из аннотаций `google.api.http`.
    ///
    /// Пусто — у службы нет транскодируемых методов.
    const ROUTES: &'static [crate::HttpRoute] = &[];

    /// Документы OpenAPI пакета контракта.
    ///
    /// Пусто — документ не сгенерирован. Одинаковые документы разных служб пакета
    /// учитываются один раз.
    const OPENAPI: &'static [crate::OpenApiDocument] = &[];

    /// Маркеры аутентификации методов из proto-контракта.
    ///
    /// Пусто — у методов службы маркеров нет. Сборка инстанса передаёт маркеры слою Auth.
    const AUTH: &'static [redup_stubgen_runtime::AuthMarker] = &[];

    /// Применить настройки сжатия к серверу службы.
    fn configure(self, compression: &crate::CompressionSettings) -> Self;

    /// Применить пределы принимаемых и отправляемых сообщений.
    ///
    /// Реализацию пишет кодогенерация. Значение по умолчанию ничего не меняет: служба,
    /// собранная без этого метода, продолжает работать.
    fn configure_limits(self, _limits: &crate::MessageLimits) -> Self {
        self
    }
}
