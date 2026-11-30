//! HTTP-маршрут, который ведёт к методу gRPC по аннотации `google.api.http`.

/// Маршрут REST-поверхности: HTTP-метод и шаблон пути, метод gRPC и вид тела запроса.
///
/// Запись готовит кодогенерация из аннотации `google.api.http`; сервер REST строит по ней
/// таблицу маршрутов и документ OpenAPI. Поля — полные имена сообщений proto без ведущей точки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HttpRoute {
    method: &'static str,
    template: &'static str,
    grpc_path: &'static str,
    body: &'static str,
    request: &'static str,
    response: &'static str,
}

impl HttpRoute {
    /// Маршрут с HTTP-методом `method`, шаблоном `template`, методом gRPC `grpc_path`,
    /// видом тела `body` и полными именами сообщений запроса и ответа.
    pub const fn new(
        method: &'static str,
        template: &'static str,
        grpc_path: &'static str,
        body: &'static str,
        request: &'static str,
        response: &'static str,
    ) -> Self {
        Self {
            method,
            template,
            grpc_path,
            body,
            request,
            response,
        }
    }

    /// HTTP-метод в верхнем регистре: `GET`, `POST`, `DELETE`, `PATCH`, `PUT` или иной.
    pub const fn method(self) -> &'static str {
        self.method
    }

    /// Шаблон пути с параметрами в фигурных скобках, начинается с `/`.
    pub const fn template(self) -> &'static str {
        self.template
    }

    /// Полный путь метода gRPC, совпадающий с путём HTTP/2.
    pub const fn grpc_path(self) -> &'static str {
        self.grpc_path
    }

    /// Вид тела запроса: `*` — всё сообщение, пусто — тела нет, иначе имя поля.
    pub const fn body(self) -> &'static str {
        self.body
    }

    /// Полное имя сообщения запроса.
    pub const fn request(self) -> &'static str {
        self.request
    }

    /// Полное имя сообщения ответа.
    pub const fn response(self) -> &'static str {
        self.response
    }
}
