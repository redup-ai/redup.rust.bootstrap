//! HTTP-коннектор канала: повторяет подключение до истечения общего бюджета.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use http::Uri;
use hyper_util::client::legacy::connect::HttpConnector;
use tower::Service;

/// Предел одной попытки подключения: зависшее соединение не съедает весь бюджет.
const ATTEMPT_TIMEOUT: Duration = Duration::from_secs(2);
/// Нижняя граница попытки: совсем короткие попытки только шумят.
const MIN_ATTEMPT_TIMEOUT: Duration = Duration::from_millis(100);
/// Первая пауза между попытками.
const FIRST_RETRY_DELAY: Duration = Duration::from_millis(100);
/// Предел паузы между попытками.
const MAX_RETRY_DELAY: Duration = Duration::from_secs(1);

/// Ошибка коннектора: причина последней неудачной попытки.
type ConnectError = Box<dyn std::error::Error + Send + Sync>;
/// Открытое транспортное соединение коннектора hyper.
type Connection = <HttpConnector as Service<Uri>>::Response;
/// Будущее подключения с повторами.
type Connecting = Pin<Box<dyn Future<Output = Result<Connection, ConnectError>> + Send>>;

/// Коннектор, который повторяет подключение, пока не истечёт `budget`.
///
/// `budget` — общий предел установления соединения, а не отдельной попытки. Одна попытка
/// ограничена [`ATTEMPT_TIMEOUT`] (или бюджетом, если он меньше), паузы между попытками растут
/// от [`FIRST_RETRY_DELAY`] до [`MAX_RETRY_DELAY`]. `None` — одна попытка без повторов: режим
/// «без ограничения» не должен держать бесконечный цикл в фоне.
pub(crate) struct RetryingConnector {
    /// HTTP-коннектор hyper: резолвинг имени и открытие TCP-соединения.
    inner: HttpConnector,
    /// Общий бюджет установления соединения.
    budget: Option<Duration>,
}

impl RetryingConnector {
    /// Коннектор с общим бюджетом `budget`.
    pub(crate) fn new(budget: Option<Duration>) -> Self {
        let mut inner = HttpConnector::new();
        // Схему решает адрес платформы: для `https` TLS-слой tonic оборачивает это соединение.
        inner.enforce_http(false);
        // HTTP/2 сам группирует сообщения в кадры; задержка Нейгла только добавляет задержку.
        inner.set_nodelay(true);
        inner.set_connect_timeout(
            budget.map(|budget| budget.min(ATTEMPT_TIMEOUT).max(MIN_ATTEMPT_TIMEOUT)),
        );
        Self { inner, budget }
    }
}

impl Service<Uri> for RetryingConnector {
    type Response = Connection;
    type Error = ConnectError;
    type Future = Connecting;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner
            .poll_ready(cx)
            .map_err(|error| Box::new(error) as ConnectError)
    }

    fn call(&mut self, uri: Uri) -> Self::Future {
        let mut inner = self.inner.clone();
        let budget = self.budget;
        Box::pin(async move {
            let deadline = budget.map(|budget| Instant::now() + budget);
            let mut delay = FIRST_RETRY_DELAY;
            loop {
                match inner.call(uri.clone()).await {
                    Ok(connection) => return Ok(connection),
                    Err(error) => {
                        let Some(deadline) = deadline else {
                            return Err(Box::new(error) as ConnectError);
                        };
                        let now = Instant::now();
                        if now >= deadline {
                            return Err(Box::new(error) as ConnectError);
                        }
                        tokio::time::sleep(delay.min(deadline - now)).await;
                        delay = (delay * 2).min(MAX_RETRY_DELAY);
                    }
                }
            }
        })
    }
}
