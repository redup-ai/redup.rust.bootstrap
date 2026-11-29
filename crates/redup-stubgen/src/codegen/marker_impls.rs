//! Аксессоры полей `[guid]` и `[hash128]`, типы `[flag]` и признак `[dense]`.

use std::fmt::Write as _;

use heck::ToShoutySnakeCase;
use prost_types::EnumDescriptorProto;

use crate::names::sanitize;
use crate::scan::{FieldDecl, HashField, MessageDecl, PackageDecl};

/// Пишет реализации маркеров пакета.
pub(crate) fn render(package: &PackageDecl<'_>, bytes: bool) -> String {
    let mut text = String::new();
    text.push_str("// Аксессоры маркеров и битовые маски контракта.\n");
    text.push_str("// Файл создан сборкой из proto-файлов; правки будут потеряны.\n\n");
    for enumeration in package.enums.iter().filter(|enumeration| enumeration.flag) {
        text.push_str(&flag_impl(
            enumeration.proto,
            &enumeration.rust_path,
            &enumeration.flags_name,
        ));
    }
    for message in &package.messages {
        text.push_str(&message_impl(message, bytes));
    }
    text
}

/// Пишет аксессоры сообщения и признак `[dense]`.
fn message_impl(message: &MessageDecl<'_>, bytes: bool) -> String {
    let mut text = String::new();
    let fields: Vec<&FieldDecl<'_>> = message
        .fields
        .iter()
        .filter(|field| field.guid || field.hash.is_some())
        .collect();
    if !fields.is_empty() {
        let _ = writeln!(text, "impl {} {{", message.rust_path);
        for field in fields {
            if field.guid {
                text.push_str(&guid_accessor(field));
            }
            if let Some(kind) = field.hash {
                text.push_str(&hash_accessor(field, kind, bytes));
            }
        }
        text.push_str("}\n\n");
    }
    if message.dense {
        let _ = writeln!(
            text,
            "impl ::redup_stubgen_runtime::Dense for {} {{}}\n",
            message.rust_path
        );
    }
    text
}

/// Аксессоры поля `[guid]`.
fn guid_accessor(field: &FieldDecl<'_>) -> String {
    let field_name = &field.rust_name;
    let mut text = String::new();
    if field.repeated {
        let _ = writeln!(text, "    /// Идентификаторы из поля `{field_name}`.");
        let _ = writeln!(
            text,
            "    pub fn {field_name}_uuids(\n        &self,\n    ) -> ::core::result::Result<::prost::alloc::vec::Vec<::redup_stubgen_runtime::Uuid>, ::redup_stubgen_runtime::MarkerError> {{\n        self.{field_name}\n            .iter()\n            .map(|value| {{\n                ::redup_stubgen_runtime::guid_from_text(value)?\n                    .ok_or_else(|| ::redup_stubgen_runtime::MarkerError::Guid(value.clone()))\n            }})\n            .collect()\n    }}"
        );
        let _ = writeln!(
            text,
            "    /// Записать идентификаторы в поле `{field_name}`."
        );
        let _ = writeln!(
            text,
            "    pub fn set_{field_name}_uuids(\n        &mut self,\n        values: &[::redup_stubgen_runtime::Uuid],\n    ) {{\n        self.{field_name} = values.iter().map(|value| value.to_string()).collect();\n    }}\n"
        );
        return text;
    }
    let _ = writeln!(
        text,
        "    /// Идентификатор из поля `{field_name}`: пустое значение — отсутствие."
    );
    if field.optional {
        let _ = writeln!(
            text,
            "    pub fn {field_name}_uuid(\n        &self,\n    ) -> ::core::result::Result<::core::option::Option<::redup_stubgen_runtime::Uuid>, ::redup_stubgen_runtime::MarkerError> {{\n        match &self.{field_name} {{\n            ::core::option::Option::Some(value) => ::redup_stubgen_runtime::guid_from_text(value),\n            ::core::option::Option::None => ::core::result::Result::Ok(::core::option::Option::None),\n        }}\n    }}"
        );
        let _ = writeln!(
            text,
            "    /// Записать идентификатор в поле `{field_name}`."
        );
        let _ = writeln!(
            text,
            "    pub fn set_{field_name}_uuid(\n        &mut self,\n        value: ::core::option::Option<::redup_stubgen_runtime::Uuid>,\n    ) {{\n        let text = ::redup_stubgen_runtime::guid_to_text(value);\n        self.{field_name} = if text.is_empty() {{\n            ::core::option::Option::None\n        }} else {{\n            ::core::option::Option::Some(text)\n        }};\n    }}\n"
        );
    } else {
        let _ = writeln!(
            text,
            "    pub fn {field_name}_uuid(\n        &self,\n    ) -> ::core::result::Result<::core::option::Option<::redup_stubgen_runtime::Uuid>, ::redup_stubgen_runtime::MarkerError> {{\n        ::redup_stubgen_runtime::guid_from_text(&self.{field_name})\n    }}"
        );
        let _ = writeln!(
            text,
            "    /// Записать идентификатор в поле `{field_name}`."
        );
        let _ = writeln!(
            text,
            "    pub fn set_{field_name}_uuid(\n        &mut self,\n        value: ::core::option::Option<::redup_stubgen_runtime::Uuid>,\n    ) {{\n        self.{field_name} = ::redup_stubgen_runtime::guid_to_text(value);\n    }}\n"
        );
    }
    text
}

/// Аксессоры поля `[hash128]`.
fn hash_accessor(field: &FieldDecl<'_>, kind: HashField, bytes: bool) -> String {
    let field_name = &field.rust_name;
    let bytes_value = if bytes {
        "::prost::bytes::Bytes::copy_from_slice(&::redup_stubgen_runtime::hash_to_bytes(value))"
    } else {
        "::redup_stubgen_runtime::hash_to_bytes(value).to_vec()"
    };
    let (read, write) = match kind {
        HashField::Bytes => (
            format!("::redup_stubgen_runtime::hash_from_bytes(&self.{field_name})"),
            bytes_value.to_owned(),
        ),
        HashField::Text => (
            format!("::redup_stubgen_runtime::hash_from_text(&self.{field_name})"),
            "::redup_stubgen_runtime::hash_to_text(value)".to_owned(),
        ),
    };
    let mut text = String::new();
    if field.repeated {
        let _ = writeln!(text, "    /// Отпечатки из поля `{field_name}`.");
        let read = match kind {
            HashField::Bytes => "::redup_stubgen_runtime::hash_from_bytes(value)",
            HashField::Text => "::redup_stubgen_runtime::hash_from_text(value)",
        };
        let _ = writeln!(
            text,
            "    pub fn {field_name}_hashes(\n        &self,\n    ) -> ::core::result::Result<::prost::alloc::vec::Vec<::redup_stubgen_runtime::Hash128>, ::redup_stubgen_runtime::MarkerError> {{\n        self.{field_name}\n            .iter()\n            .map(|value| {read})\n            .collect()\n    }}"
        );
        let write = match kind {
            HashField::Bytes if bytes => {
                "::prost::bytes::Bytes::copy_from_slice(&::redup_stubgen_runtime::hash_to_bytes(*value))"
            }
            HashField::Bytes => "::redup_stubgen_runtime::hash_to_bytes(*value).to_vec()",
            HashField::Text => "::redup_stubgen_runtime::hash_to_text(*value)",
        };
        let _ = writeln!(text, "    /// Записать отпечатки в поле `{field_name}`.");
        let _ = writeln!(
            text,
            "    pub fn set_{field_name}_hashes(\n        &mut self,\n        values: &[::redup_stubgen_runtime::Hash128],\n    ) {{\n        self.{field_name} = values.iter().map(|value| {write}).collect();\n    }}\n"
        );
        return text;
    }
    let _ = writeln!(text, "    /// Отпечаток из поля `{field_name}`.");
    if field.optional {
        let read = match kind {
            HashField::Bytes => "::redup_stubgen_runtime::hash_from_bytes(value)",
            HashField::Text => "::redup_stubgen_runtime::hash_from_text(value)",
        };
        let _ = writeln!(
            text,
            "    pub fn {field_name}_hash(\n        &self,\n    ) -> ::core::result::Result<::core::option::Option<::redup_stubgen_runtime::Hash128>, ::redup_stubgen_runtime::MarkerError> {{\n        match &self.{field_name} {{\n            ::core::option::Option::Some(value) => ::core::result::Result::map(\n                {read},\n                ::core::option::Option::Some,\n            ),\n            ::core::option::Option::None => ::core::result::Result::Ok(::core::option::Option::None),\n        }}\n    }}"
        );
        let _ = writeln!(text, "    /// Записать отпечаток в поле `{field_name}`.");
        let _ = writeln!(
            text,
            "    pub fn set_{field_name}_hash(\n        &mut self,\n        value: ::core::option::Option<::redup_stubgen_runtime::Hash128>,\n    ) {{\n        self.{field_name} = value.map(|value| {{ {write} }});\n    }}\n"
        );
    } else {
        let _ = writeln!(
            text,
            "    pub fn {field_name}_hash(\n        &self,\n    ) -> ::core::result::Result<::redup_stubgen_runtime::Hash128, ::redup_stubgen_runtime::MarkerError> {{\n        {read}\n    }}"
        );
        let _ = writeln!(text, "    /// Записать отпечаток в поле `{field_name}`.");
        let _ = writeln!(
            text,
            "    pub fn set_{field_name}_hash(\n        &mut self,\n        value: ::redup_stubgen_runtime::Hash128,\n    ) {{\n        self.{field_name} = {write};\n    }}\n"
        );
    }
    text
}

/// Битовые маски перечисления `[flag]`.
fn flag_impl(enumeration: &EnumDescriptorProto, rust_path: &str, flags_name: &str) -> String {
    let constants = flag_constants(enumeration);
    let mut text = String::new();
    let _ = writeln!(
        text,
        "::redup_stubgen_runtime::bitflags! {{\n    /// Битовая маска перечисления `{}`.\n    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]\n    pub struct {flags_name}: i32 {{",
        enumeration.name()
    );
    for (name, value, proto_name) in &constants {
        let _ = writeln!(
            text,
            "        /// Значение `{proto_name}`.\n        const {name} = {value};"
        );
    }
    text.push_str("    }\n}\n\n");
    let _ = writeln!(
        text,
        "impl {flags_name} {{\n    /// Маска из значения поля перечисления.\n    pub fn from_value(value: i32) -> Self {{\n        Self::from_bits_truncate(value)\n    }}\n\n    /// Значение поля перечисления.\n    pub fn to_value(self) -> i32 {{\n        self.bits()\n    }}\n}}\n"
    );
    let _ = writeln!(
        text,
        "impl {rust_path} {{\n    /// Битовая маска значения.\n    pub fn flags(self) -> {flags_name} {{\n        {flags_name}::from_value(self as i32)\n    }}\n}}\n"
    );
    text
}

/// Имена и значения констант маски: общий префикс снимается, если он есть у всех.
fn flag_constants(enumeration: &EnumDescriptorProto) -> Vec<(String, i32, String)> {
    let prefix = format!("{}_", enumeration.name().to_shouty_snake_case());
    let values: Vec<(&str, i32)> = enumeration
        .value
        .iter()
        .filter_map(|value| (value.number() != 0).then_some((value.name(), value.number())))
        .collect();
    let all_prefixed = values.iter().all(|(name, _)| {
        name.strip_prefix(&prefix)
            .is_some_and(|rest| !rest.is_empty())
    });
    values
        .into_iter()
        .map(|(name, bits)| {
            let short = if all_prefixed {
                name.strip_prefix(&prefix).unwrap_or(name)
            } else {
                name
            };
            (
                sanitize(&short.to_shouty_snake_case()),
                bits,
                name.to_owned(),
            )
        })
        .collect()
}
