//! Обход дескрипторов контракта: сущности, маркеры и диагностики.
//!
//! Обход идёт по всем файлам, для которых prost пишет код. Маркеры проверяются на месте: маркер
//! не на своей сущности, неверный тип поля, опечатка в теге и конфликт маркеров аутентификации —
//! ошибки; поле не в `snake_case` и `[mcp]` без комментария — предупреждения.

use std::collections::HashMap;

use prost_types::field_descriptor_proto::{Label, Type};
use prost_types::{
    DescriptorProto, EnumDescriptorProto, FieldDescriptorProto, FileDescriptorProto,
    MethodDescriptorProto, ServiceDescriptorProto,
};

use crate::comments::{self, Comment, Index};
use crate::diagnostics::Diagnostic;
use crate::markers::{self, Marker};
use crate::names::{self, snake, upper_camel};

/// Коды диагностик.
pub(crate) mod codes {
    /// Маркер не подходит типу поля.
    pub(crate) const WRONG_TYPE: &str = "SG0101";
    /// Поле не в `snake_case`.
    pub(crate) const FIELD_CASE: &str = "SG0103";
    /// Тег похож на маркер, но с опечаткой.
    pub(crate) const NEAR_MISS: &str = "SG0104";
    /// `[mcp]` на потоковом методе.
    pub(crate) const MCP_STREAM: &str = "SG0105";
    /// Неверное имя инструмента.
    pub(crate) const MCP_NAME: &str = "SG0106";
    /// `[mcp]` без комментария.
    pub(crate) const MCP_NO_COMMENT: &str = "SG0107";
    /// Дубликат имени инструмента.
    pub(crate) const MCP_DUPLICATE: &str = "SG0108";
    /// Конфликт маркеров аутентификации.
    pub(crate) const AUTH_CONFLICT: &str = "SG0109";
    /// Маркер не на своей сущности.
    pub(crate) const WRONG_ENTITY: &str = "SG0110";
    /// Известный тип в сигнатуре RPC генерируется скаляром.
    pub(crate) const WKT_SCALAR: &str = "SG0113";
}

/// Известные типы, которые при умолчаниях заменяются скаляром.
///
/// Такой тип в сигнатуре RPC превращается в `super::bool` и не компилируется. Остальные
/// известные типы либо ведут на путь (`::prost_types::Timestamp`), либо допустимы скалярами
/// (`()`, `::prost::alloc::string::String`), поэтому сигнатуры с ними собираются и без режима
/// `well_known_types`.
const WKT_SCALARS: &[&str] = &[
    ".google.protobuf.BoolValue",
    ".google.protobuf.DoubleValue",
    ".google.protobuf.FloatValue",
    ".google.protobuf.Int32Value",
    ".google.protobuf.Int64Value",
    ".google.protobuf.UInt32Value",
    ".google.protobuf.UInt64Value",
];

/// Ограничение имени инструмента MCP.
const MCP_NAME_LIMIT: usize = 64;

/// Значение поля `[hash128]`: в каком виде оно хранится.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HashField {
    /// Поле `bytes`.
    Bytes,
    /// Поле `string`.
    Text,
}

/// Поле сообщения с разобранными маркерами.
pub(crate) struct FieldDecl<'a> {
    /// Описание поля.
    pub(crate) proto: &'a FieldDescriptorProto,
    /// Имя поля в Rust: `snake_case`, как у prost.
    pub(crate) rust_name: String,
    /// Комментарий поля.
    pub(crate) comment: Comment,
    /// Значение может отсутствовать: `optional` или обёртка.
    pub(crate) optional: bool,
    /// Поле повторяется.
    pub(crate) repeated: bool,
    /// Поле размечено `[guid]`.
    pub(crate) guid: bool,
    /// Поле размечено `[hash128]`.
    pub(crate) hash: Option<HashField>,
    /// Поле — словарь `map`.
    pub(crate) map: bool,
}

/// Сообщение с разобранными маркерами.
pub(crate) struct MessageDecl<'a> {
    /// Полное имя типа proto: `.pkg.Outer.Inner`.
    pub(crate) proto_name: String,
    /// Путь к типу внутри модуля пакета.
    pub(crate) rust_path: String,
    /// Комментарий сообщения.
    pub(crate) comment: Comment,
    /// Сообщение размечено `[dense]`.
    pub(crate) dense: bool,
    /// Поля сообщения.
    pub(crate) fields: Vec<FieldDecl<'a>>,
}

/// Перечисление с разобранными маркерами.
pub(crate) struct EnumDecl<'a> {
    /// Описание перечисления.
    pub(crate) proto: &'a EnumDescriptorProto,
    /// Полное имя типа proto без ведущей точки.
    pub(crate) proto_name: String,
    /// Комментарий перечисления.
    pub(crate) comment: Comment,
    /// Путь к перечислению внутри модуля пакета.
    pub(crate) rust_path: String,
    /// Имя типа битовой маски.
    pub(crate) flags_name: String,
    /// Перечисление размечено `[flag]`.
    pub(crate) flag: bool,
}

/// Вид значения параметра инструмента MCP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ParamType {
    /// Строка.
    String,
    /// Байты.
    Bytes,
    /// Логическое значение.
    Bool,
    /// Целое 32 бита со знаком.
    Int32,
    /// Целое 64 бита со знаком.
    Int64,
    /// Целое 32 бита без знака.
    Uint32,
    /// Целое 64 бита без знака.
    Uint64,
    /// Число одинарной точности.
    Float,
    /// Число двойной точности.
    Double,
    /// Идентификатор: строка в записи UUID.
    Guid,
    /// Отпечаток: 128-битное значение в шестнадцатеричной записи.
    Hash128,
    /// Перечисление: полное имя типа proto.
    Enum(String),
    /// Известный тип: полное имя типа proto.
    Message(String),
}

/// Параметр инструмента MCP из простого поля запроса.
pub(crate) struct ParamDecl {
    /// Имя параметра.
    pub(crate) name: String,
    /// Описание поля.
    pub(crate) description: String,
    /// Вид значения.
    pub(crate) kind: ParamType,
    /// Значение повторяется.
    pub(crate) repeated: bool,
}

/// Уровень идемпотентности метода.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Idempotency {
    /// Опция не задана.
    Unknown,
    /// Побочных эффектов нет.
    NoSideEffects,
    /// Метод идемпотентен.
    Idempotent,
}

impl Idempotency {
    /// Имя в сгенерированном коде.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Unknown => "Unknown",
            Self::NoSideEffects => "NoSideEffects",
            Self::Idempotent => "Idempotent",
        }
    }
}

/// Инструмент MCP, объявленный методом.
pub(crate) struct ToolDecl {
    /// Имя инструмента.
    pub(crate) name: String,
    /// Описание инструмента.
    pub(crate) description: String,
    /// Полное имя типа запроса.
    pub(crate) request: String,
    /// Описание типа запроса — для неразложимого параметра.
    pub(crate) request_description: String,
    /// Параметры, если запрос раскладывается на простые поля.
    pub(crate) params: Vec<ParamDecl>,
    /// Запрос раскладывается на простые поля.
    pub(crate) flattened: bool,
    /// Уровень идемпотентности из опции метода.
    pub(crate) idempotency: Idempotency,
}

/// Метод службы с разобранными маркерами.
pub(crate) struct MethodDecl<'a> {
    /// Описание метода.
    pub(crate) proto: &'a MethodDescriptorProto,
    /// Комментарий метода.
    pub(crate) comment: Comment,
    /// Полный путь gRPC.
    pub(crate) path: String,
    /// Инструмент MCP, если метод размечен.
    pub(crate) tool: Option<ToolDecl>,
    /// Маркеры аутентификации метода.
    pub(crate) auth: Vec<Marker>,
}

/// Служба с разобранными методами.
pub(crate) struct ServiceDecl<'a> {
    /// Имя службы.
    pub(crate) name: String,
    /// Методы службы.
    pub(crate) methods: Vec<MethodDecl<'a>>,
}

/// Код одного пакета контракта.
pub(crate) struct PackageDecl<'a> {
    /// Имя пакета.
    pub(crate) name: &'a str,
    /// Сообщения пакета.
    pub(crate) messages: Vec<MessageDecl<'a>>,
    /// Перечисления пакета.
    pub(crate) enums: Vec<EnumDecl<'a>>,
    /// Службы пакета.
    pub(crate) services: Vec<ServiceDecl<'a>>,
}

/// Результат обхода: пакеты контракта и диагностики.
pub(crate) struct Scanned<'a> {
    /// Пакеты в порядке появления в наборе дескрипторов.
    pub(crate) packages: Vec<PackageDecl<'a>>,
    /// Найденные проблемы.
    pub(crate) diagnostics: Vec<Diagnostic>,
}

/// Обходит файлы `files`, для которых есть сгенерированный код.
///
/// `generated` — имена пакетов, для которых prost написал файл; `well_known` — известные типы
/// генерируются локально (`json` или `well_known_types`), и сигнатуры с ними собираются.
pub(crate) fn scan<'a>(
    files: &'a [FileDescriptorProto],
    generated: &[String],
    well_known: bool,
) -> Scanned<'a> {
    let mut scanned = Scanned {
        packages: Vec::new(),
        diagnostics: Vec::new(),
    };
    for file in files {
        let Some(package) = file.package.as_deref() else {
            continue;
        };
        if package.is_empty()
            || !generated.iter().any(|name| name == package)
            || is_third_party(file)
        {
            continue;
        }
        let position = match scanned
            .packages
            .iter()
            .position(|decl| decl.name == package)
        {
            Some(position) => position,
            None => {
                scanned.packages.push(PackageDecl {
                    name: package,
                    messages: Vec::new(),
                    enums: Vec::new(),
                    services: Vec::new(),
                });
                scanned.packages.len() - 1
            }
        };
        let index = Index::of(file);
        let mut diagnostics = Vec::new();
        let declared = &mut scanned.packages[position];
        for (number, message) in file.message_type.iter().enumerate() {
            walk_message(
                file.name(),
                package,
                &mut Vec::new(),
                message,
                &[comments::path::MESSAGE, index_i32(number)],
                &index,
                &mut declared.messages,
                &mut declared.enums,
                &mut diagnostics,
            );
        }
        for (number, enumeration) in file.enum_type.iter().enumerate() {
            walk_enum(
                file.name(),
                package,
                &[],
                enumeration,
                &[comments::path::ENUM, index_i32(number)],
                &index,
                &mut declared.enums,
                &mut diagnostics,
            );
        }
        scanned.diagnostics.append(&mut diagnostics);
    }
    let message_index: HashMap<String, (usize, usize)> = scanned
        .packages
        .iter()
        .enumerate()
        .flat_map(|(package, decl)| {
            decl.messages
                .iter()
                .enumerate()
                .map(move |(message, data)| (data.proto_name.clone(), (package, message)))
        })
        .collect();
    let mut services: Vec<Vec<ServiceDecl<'a>>> =
        scanned.packages.iter().map(|_| Vec::new()).collect();
    let mut tool_names = HashMap::new();
    for file in files {
        let Some(package) = file.package.as_deref() else {
            continue;
        };
        let Some(position) = scanned
            .packages
            .iter()
            .position(|decl| decl.name == package)
        else {
            continue;
        };
        let index = Index::of(file);
        let mut diagnostics = Vec::new();
        for (number, service) in file.service.iter().enumerate() {
            services[position].push(walk_service(
                file.name(),
                package,
                service,
                &[comments::path::SERVICE, index_i32(number)],
                &index,
                &scanned.packages,
                &message_index,
                well_known,
                &mut diagnostics,
                &mut tool_names,
            ));
        }
        scanned.diagnostics.append(&mut diagnostics);
    }
    for (position, found) in services.into_iter().enumerate() {
        scanned.packages[position].services = found;
    }
    scanned
}

/// Файлы сторонних контрактов: их маркеры не наши.
fn is_third_party(file: &FileDescriptorProto) -> bool {
    file.name().starts_with("google/")
        || file
            .package
            .as_deref()
            .is_some_and(|package| package.starts_with("google.") || package == "google")
}

/// Обходит сообщение и вложенные типы.
#[allow(clippy::too_many_arguments)]
fn walk_message<'a>(
    file: &str,
    package: &str,
    ancestors: &mut Vec<String>,
    message: &'a DescriptorProto,
    path: &[i32],
    index: &Index,
    messages: &mut Vec<MessageDecl<'a>>,
    enums: &mut Vec<EnumDecl<'a>>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let name = message.name();
    let entity = format!("message {}", display_name(package, ancestors, name));
    let comment = index.get(path);
    let parsed = markers::parse(&comment.leading, &comment.trailing);
    report_near_misses(file, &entity, &parsed, diagnostics);
    let mut dense = false;
    for found in &parsed.markers {
        match found.marker {
            Marker::Dense => dense = true,
            _ => wrong_entity(file, &entity, &found.text, diagnostics),
        }
    }
    let mut fields = Vec::new();
    for (number, field) in message.field.iter().enumerate() {
        let field_path = [path, &[comments::path::FIELD, index_i32(number)]].concat();
        let map = is_map_field(message, field);
        fields.push(walk_field(
            file,
            package,
            ancestors,
            name,
            field,
            &field_path,
            index,
            map,
            diagnostics,
        ));
    }
    for (number, oneof) in message.oneof_decl.iter().enumerate() {
        let oneof_path = [path, &[8, index_i32(number)]].concat();
        let oneof_comment = index.get(&oneof_path);
        let oneof_parsed = markers::parse(&oneof_comment.leading, &oneof_comment.trailing);
        let oneof_entity = format!(
            "oneof {}.{}",
            entity.trim_start_matches("message "),
            oneof.name()
        );
        report_near_misses(file, &oneof_entity, &oneof_parsed, diagnostics);
        for found in &oneof_parsed.markers {
            wrong_entity(file, &oneof_entity, &found.text, diagnostics);
        }
    }
    messages.push(MessageDecl {
        proto_name: full_name(package, ancestors, name),
        rust_path: rust_message_path(ancestors, name),
        comment,
        dense,
        fields,
    });
    for (number, nested) in message.nested_type.iter().enumerate() {
        if nested
            .options
            .as_ref()
            .is_some_and(|options| options.map_entry())
        {
            continue;
        }
        ancestors.push(name.to_owned());
        let nested_path = [path, &[comments::path::NESTED_MESSAGE, index_i32(number)]].concat();
        walk_message(
            file,
            package,
            ancestors,
            nested,
            &nested_path,
            index,
            messages,
            enums,
            diagnostics,
        );
        ancestors.pop();
    }
    for (number, enumeration) in message.enum_type.iter().enumerate() {
        ancestors.push(name.to_owned());
        let enum_path = [path, &[comments::path::NESTED_ENUM, index_i32(number)]].concat();
        walk_enum(
            file,
            package,
            ancestors,
            enumeration,
            &enum_path,
            index,
            enums,
            diagnostics,
        );
        ancestors.pop();
    }
}

/// Обходит поле сообщения.
#[allow(clippy::too_many_arguments)]
fn walk_field<'a>(
    file: &str,
    package: &str,
    ancestors: &[String],
    message: &str,
    field: &'a FieldDescriptorProto,
    path: &[i32],
    index: &Index,
    map: bool,
    diagnostics: &mut Vec<Diagnostic>,
) -> FieldDecl<'a> {
    let entity = format!(
        "field {}.{}",
        display_name(package, ancestors, message),
        field.name()
    );
    let comment = index.get(path);
    let parsed = markers::parse(&comment.leading, &comment.trailing);
    report_near_misses(file, &entity, &parsed, diagnostics);
    let mut guid = false;
    let mut hash = None;
    for found in &parsed.markers {
        match found.marker {
            Marker::Guid => {
                if is_string(field) {
                    guid = true;
                } else {
                    diagnostics.push(Diagnostic::error(
                        codes::WRONG_TYPE,
                        file,
                        &entity,
                        "the [guid] marker needs a string or StringValue field",
                    ));
                }
            }
            Marker::Hash128 => match hash_kind(field) {
                Some(kind) => hash = Some(kind),
                None => diagnostics.push(Diagnostic::error(
                    codes::WRONG_TYPE,
                    file,
                    &entity,
                    "the [hash128] marker needs a bytes or string field",
                )),
            },
            _ => wrong_entity(file, &entity, &found.text, diagnostics),
        }
    }
    if !snake_case(field.name()) {
        diagnostics.push(Diagnostic::warning(
            codes::FIELD_CASE,
            file,
            &entity,
            "the field name is not snake_case",
        ));
    }
    FieldDecl {
        proto: field,
        rust_name: snake(field.name()),
        comment,
        optional: field.proto3_optional()
            || field.type_name() == ".google.protobuf.StringValue"
            || field.type_name() == ".google.protobuf.BytesValue",
        repeated: field.label() == Label::Repeated,
        guid,
        hash,
        map,
    }
}

/// Поле — словарь: повторяющееся сообщение, вложенный тип которого размечен `map_entry`.
fn is_map_field(message: &DescriptorProto, field: &FieldDescriptorProto) -> bool {
    if field.r#type() != Type::Message || field.label() != Label::Repeated {
        return false;
    }
    let type_name = field.type_name();
    let short = type_name.rsplit('.').next().unwrap_or(type_name);
    message.nested_type.iter().any(|nested| {
        nested.name() == short
            && nested
                .options
                .as_ref()
                .is_some_and(|options| options.map_entry())
    })
}

/// Обходит перечисление.
#[allow(clippy::too_many_arguments)]
fn walk_enum<'a>(
    file: &str,
    package: &str,
    ancestors: &[String],
    enumeration: &'a EnumDescriptorProto,
    path: &[i32],
    index: &Index,
    enums: &mut Vec<EnumDecl<'a>>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let name = enumeration.name();
    let entity = format!("enum {}", display_name(package, ancestors, name));
    let comment = index.get(path);
    let parsed = markers::parse(&comment.leading, &comment.trailing);
    report_near_misses(file, &entity, &parsed, diagnostics);
    let mut flag = false;
    for found in &parsed.markers {
        match found.marker {
            Marker::Flag => flag = true,
            _ => wrong_entity(file, &entity, &found.text, diagnostics),
        }
    }
    for (number, value) in enumeration.value.iter().enumerate() {
        let value_path = [path, &[comments::path::ENUM_VALUE, index_i32(number)]].concat();
        let value_comment = index.get(&value_path);
        let value_parsed = markers::parse(&value_comment.leading, &value_comment.trailing);
        let value_entity = format!("{entity}.{}", value.name());
        report_near_misses(file, &value_entity, &value_parsed, diagnostics);
        for found in &value_parsed.markers {
            wrong_entity(file, &value_entity, &found.text, diagnostics);
        }
    }
    enums.push(EnumDecl {
        proto: enumeration,
        proto_name: display_name(package, ancestors, name),
        comment: index.get(path),
        rust_path: rust_enum_path(ancestors, name),
        flags_name: flag_name(ancestors, name),
        flag,
    });
}

/// Обходит службу и методы.
#[allow(clippy::too_many_arguments)]
fn walk_service<'a>(
    file: &str,
    package: &str,
    service: &'a ServiceDescriptorProto,
    path: &[i32],
    index: &Index,
    packages: &[PackageDecl<'a>],
    messages: &HashMap<String, (usize, usize)>,
    well_known: bool,
    diagnostics: &mut Vec<Diagnostic>,
    tool_names: &mut HashMap<String, ()>,
) -> ServiceDecl<'a> {
    let name = service.name();
    let entity = format!("service {package}.{name}");
    let comment = index.get(path);
    let parsed = markers::parse(&comment.leading, &comment.trailing);
    report_near_misses(file, &entity, &parsed, diagnostics);
    for found in &parsed.markers {
        wrong_entity(file, &entity, &found.text, diagnostics);
    }
    let mut methods = Vec::new();
    for (number, method) in service.method.iter().enumerate() {
        let method_path = [path, &[comments::path::METHOD, index_i32(number)]].concat();
        methods.push(walk_method(
            file,
            package,
            name,
            method,
            &method_path,
            index,
            packages,
            messages,
            well_known,
            diagnostics,
            tool_names,
        ));
    }
    ServiceDecl {
        name: name.to_owned(),
        methods,
    }
}

/// Обходит метод службы.
#[allow(clippy::too_many_arguments)]
fn walk_method<'a>(
    file: &str,
    package: &str,
    service: &str,
    method: &'a MethodDescriptorProto,
    path: &[i32],
    index: &Index,
    packages: &[PackageDecl<'a>],
    messages: &HashMap<String, (usize, usize)>,
    well_known: bool,
    diagnostics: &mut Vec<Diagnostic>,
    tool_names: &mut HashMap<String, ()>,
) -> MethodDecl<'a> {
    let name = method.name();
    let full_path = names::method_path(package, service, name);
    let entity = format!("rpc {package}.{service}.{name}");
    if !well_known {
        report_wkt_scalars(file, &entity, method, diagnostics);
    }
    let comment = index.get(path);
    let parsed = markers::parse(&comment.leading, &comment.trailing);
    report_near_misses(file, &entity, &parsed, diagnostics);
    let mut auth = Vec::new();
    let mut tool = None;
    for found in &parsed.markers {
        match &found.marker {
            Marker::Mcp(tool_name) => {
                if method.client_streaming() || method.server_streaming() {
                    diagnostics.push(Diagnostic::error(
                        codes::MCP_STREAM,
                        file,
                        &entity,
                        "the [mcp] marker is only allowed on unary methods",
                    ));
                    continue;
                }
                let default_name = default_tool_name(service, name);
                let tool_name = tool_name.as_deref().unwrap_or(&default_name);
                if !valid_tool_name(tool_name) {
                    diagnostics.push(Diagnostic::error(
                        codes::MCP_NAME,
                        file,
                        &entity,
                        format!("the MCP tool name '{tool_name}' is invalid"),
                    ));
                    continue;
                }
                if tool_names.insert(tool_name.to_owned(), ()).is_some() {
                    diagnostics.push(Diagnostic::error(
                        codes::MCP_DUPLICATE,
                        file,
                        &entity,
                        format!("the MCP tool name '{tool_name}' is declared twice"),
                    ));
                }
                let description = markers::strip_known_tags(&comment.text());
                if description.is_empty() {
                    diagnostics.push(Diagnostic::warning(
                        codes::MCP_NO_COMMENT,
                        file,
                        &entity,
                        "the method with [mcp] has no comment: the tool description is empty",
                    ));
                }
                let request = method.input_type();
                let request_message = messages
                    .get(request)
                    .map(|(package, message)| &packages[*package].messages[*message]);
                let (params, flattened, request_description) = flatten(request, request_message);
                tool = Some(ToolDecl {
                    name: tool_name.to_owned(),
                    description,
                    request: request.to_owned(),
                    request_description,
                    params,
                    flattened,
                    idempotency: idempotency(method),
                });
            }
            marker if marker.is_auth() => auth.push(marker.clone()),
            _ => wrong_entity(file, &entity, &found.text, diagnostics),
        }
    }
    if auth.len() > 1 {
        diagnostics.push(Diagnostic::error(
            codes::AUTH_CONFLICT,
            file,
            &entity,
            "the method has two authentication markers",
        ));
    }
    MethodDecl {
        proto: method,
        comment,
        path: full_path,
        tool,
        auth,
    }
}

/// Сообщает об известных типах в сигнатуре RPC, которые будут сгенерированы скалярами.
fn report_wkt_scalars(
    file: &str,
    entity: &str,
    method: &MethodDescriptorProto,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for (role, found) in [
        ("input", method.input_type()),
        ("output", method.output_type()),
    ] {
        if !WKT_SCALARS.contains(&found) {
            continue;
        }
        let name = found.trim_start_matches('.');
        diagnostics.push(Diagnostic::error(
            codes::WKT_SCALAR,
            file,
            entity,
            format!(
                "the RPC {role} {name} is generated as a scalar: \
                 enable well_known_types in the configuration"
            ),
        ));
    }
}

/// Параметры инструмента из простых полей запроса и описание типа запроса.
fn flatten(request: &str, message: Option<&MessageDecl<'_>>) -> (Vec<ParamDecl>, bool, String) {
    let Some(message) = message else {
        return standalone(request);
    };
    let description = markers::strip_known_tags(&message.comment.text());
    let mut params = Vec::new();
    for field in &message.fields {
        let Some((kind, repeated)) = simple_type(field.proto) else {
            return (Vec::new(), false, description);
        };
        let kind = if field.guid {
            ParamType::Guid
        } else if field.hash.is_some() {
            ParamType::Hash128
        } else {
            kind
        };
        let mut description = markers::strip_known_tags(&field.comment.text());
        if field.hash.is_some() {
            description.push_str(" (128-bit hexadecimal string)");
        }
        params.push(ParamDecl {
            name: field.rust_name.clone(),
            description,
            kind,
            repeated,
        });
    }
    (params, true, description)
}

/// Инструмент с запросом-известным типом: параметр `value` или отсутствие параметров.
fn standalone(request: &str) -> (Vec<ParamDecl>, bool, String) {
    let kind = match request {
        ".google.protobuf.Empty" => return (Vec::new(), true, String::new()),
        ".google.protobuf.StringValue" => ParamType::String,
        ".google.protobuf.BytesValue" => ParamType::Bytes,
        ".google.protobuf.BoolValue" => ParamType::Bool,
        ".google.protobuf.Int32Value" => ParamType::Int32,
        ".google.protobuf.Int64Value" => ParamType::Int64,
        ".google.protobuf.UInt32Value" => ParamType::Uint32,
        ".google.protobuf.UInt64Value" => ParamType::Uint64,
        ".google.protobuf.FloatValue" => ParamType::Float,
        ".google.protobuf.DoubleValue" => ParamType::Double,
        ".google.protobuf.Timestamp" | ".google.protobuf.Duration" => {
            return (
                vec![ParamDecl {
                    name: "value".to_owned(),
                    description: String::new(),
                    kind: ParamType::Message(request.to_owned()),
                    repeated: false,
                }],
                true,
                String::new(),
            );
        }
        _ => return (Vec::new(), false, String::new()),
    };
    (
        vec![ParamDecl {
            name: "value".to_owned(),
            description: String::new(),
            kind,
            repeated: false,
        }],
        true,
        String::new(),
    )
}

/// Простой тип поля: скаляр или перечисление, возможно повторяемое.
fn simple_type(field: &FieldDescriptorProto) -> Option<(ParamType, bool)> {
    if (field.oneof_index.is_some() && !field.proto3_optional())
        || field.type_name().starts_with(".google.protobuf.")
    {
        return None;
    }
    let repeated = field.label() == Label::Repeated;
    let kind = match field.r#type() {
        Type::String => ParamType::String,
        Type::Bytes => ParamType::Bytes,
        Type::Bool => ParamType::Bool,
        Type::Int32 | Type::Sint32 | Type::Sfixed32 => ParamType::Int32,
        Type::Int64 | Type::Sint64 | Type::Sfixed64 => ParamType::Int64,
        Type::Uint32 | Type::Fixed32 => ParamType::Uint32,
        Type::Uint64 | Type::Fixed64 => ParamType::Uint64,
        Type::Float => ParamType::Float,
        Type::Double => ParamType::Double,
        Type::Enum => ParamType::Enum(field.type_name().to_owned()),
        Type::Message | Type::Group => return None,
    };
    Some((kind, repeated))
}

/// Уровень идемпотентности метода из опции.
fn idempotency(method: &MethodDescriptorProto) -> Idempotency {
    match method
        .options
        .as_ref()
        .and_then(|options| options.idempotency_level)
        .unwrap_or_default()
    {
        1 => Idempotency::NoSideEffects,
        2 => Idempotency::Idempotent,
        _ => Idempotency::Unknown,
    }
}

/// Сообщает об опечатках в тегах комментария.
fn report_near_misses(
    file: &str,
    entity: &str,
    parsed: &markers::Parsed,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for near in &parsed.near_misses {
        diagnostics.push(Diagnostic::error(
            codes::NEAR_MISS,
            file,
            entity,
            format!(
                "the tag {} looks like the [{}] marker",
                near.text, near.suggestion
            ),
        ));
    }
}

/// Сообщает о маркере не на своей сущности.
fn wrong_entity(file: &str, entity: &str, tag: &str, diagnostics: &mut Vec<Diagnostic>) {
    diagnostics.push(Diagnostic::error(
        codes::WRONG_ENTITY,
        file,
        entity,
        format!("the marker {tag} is not allowed here"),
    ));
}

/// Поле — строка (в том числе повторяемая) или `StringValue`.
fn is_string(field: &FieldDescriptorProto) -> bool {
    match field.r#type() {
        Type::String => true,
        Type::Message => {
            field.label() != Label::Repeated && field.type_name() == ".google.protobuf.StringValue"
        }
        _ => false,
    }
}

/// Вид хранения отпечатка в поле.
fn hash_kind(field: &FieldDescriptorProto) -> Option<HashField> {
    match field.r#type() {
        Type::Bytes => Some(HashField::Bytes),
        Type::String => Some(HashField::Text),
        _ => None,
    }
}

/// Имя инструмента по умолчанию: служба без суффикса `_service` и метод.
fn default_tool_name(service: &str, method: &str) -> String {
    let service = snake(service);
    let service = service.strip_suffix("_service").unwrap_or(&service);
    format!("{service}_{}", snake(method))
}

/// Имя инструмента допустимо: до 64 символов, нижний регистр, цифры и `_`.
fn valid_tool_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MCP_NAME_LIMIT
        && name
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_lowercase())
        && name.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        })
}

/// Имя поля в `snake_case`.
fn snake_case(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_lowercase())
        && name.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        })
}

/// Путь к сообщению внутри модуля пакета.
fn rust_message_path(ancestors: &[String], name: &str) -> String {
    let mut parts: Vec<String> = ancestors.iter().map(|parent| snake(parent)).collect();
    parts.push(upper_camel(name));
    parts.join("::")
}

/// Путь к перечислению внутри модуля пакета.
fn rust_enum_path(ancestors: &[String], name: &str) -> String {
    rust_message_path(ancestors, name)
}

/// Имя типа битовой маски: имена предков и перечисления без разделителей.
fn flag_name(ancestors: &[String], name: &str) -> String {
    let mut value = String::new();
    for ancestor in ancestors {
        value.push_str(&upper_camel(ancestor));
    }
    value.push_str(&upper_camel(name));
    value.push_str("Flags");
    value
}

/// Полное имя типа proto.
fn full_name(package: &str, ancestors: &[String], name: &str) -> String {
    let mut value = format!(".{package}");
    for ancestor in ancestors {
        value.push('.');
        value.push_str(ancestor);
    }
    value.push('.');
    value.push_str(name);
    value
}

/// Полное имя сущности для диагностики.
fn display_name(package: &str, ancestors: &[String], name: &str) -> String {
    full_name(package, ancestors, name)
        .trim_start_matches('.')
        .to_owned()
}

/// Число пути `SourceCodeInfo` в `i32`.
fn index_i32(index: usize) -> i32 {
    i32::try_from(index).unwrap_or(i32::MAX)
}
