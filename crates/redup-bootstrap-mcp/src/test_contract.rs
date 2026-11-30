//! Небольшой контракт для проверок схемы и аргументов без сборки кода.

use prost::Message as _;
use prost_reflect::DescriptorPool;
use prost_types::{
    DescriptorProto, FieldDescriptorProto, FileDescriptorProto, FileDescriptorSet,
    MethodDescriptorProto, ServiceDescriptorProto,
};

/// Набор дескрипторов тестового контракта.
pub(crate) fn descriptor() -> Vec<u8> {
    let field =
        |name: &str, number: i32, kind: i32, label: i32, type_name: &str| FieldDescriptorProto {
            name: Some(name.to_owned()),
            number: Some(number),
            label: Some(label),
            r#type: Some(kind),
            type_name: (!type_name.is_empty()).then(|| type_name.to_owned()),
            ..Default::default()
        };
    let flat = DescriptorProto {
        name: Some("Flat".to_owned()),
        field: vec![field("hash", 1, 12, 1, ""), field("parts", 2, 9, 3, "")],
        ..Default::default()
    };
    let blob = DescriptorProto {
        name: Some("Blob".to_owned()),
        field: vec![
            field("hash", 1, 12, 1, ""),
            field("parent", 2, 12, 1, ""),
            field("parts", 3, 9, 3, ""),
            field("size", 4, 3, 1, ""),
        ],
        ..Default::default()
    };
    let reply = DescriptorProto {
        name: Some("Reply".to_owned()),
        ..Default::default()
    };
    let method = |name: &str, input: &str| MethodDescriptorProto {
        name: Some(name.to_owned()),
        input_type: Some(input.to_owned()),
        output_type: Some(".test.Reply".to_owned()),
        ..Default::default()
    };
    let service = ServiceDescriptorProto {
        name: Some("Service".to_owned()),
        method: vec![method("Flat", ".test.Flat"), method("Whole", ".test.Blob")],
        ..Default::default()
    };
    let file = FileDescriptorProto {
        name: Some("test.proto".to_owned()),
        package: Some("test".to_owned()),
        syntax: Some("proto3".to_owned()),
        message_type: vec![flat, blob, reply],
        service: vec![service],
        ..Default::default()
    };
    FileDescriptorSet { file: vec![file] }.encode_to_vec()
}

/// Пул тестового контракта.
pub(crate) fn pool() -> DescriptorPool {
    DescriptorPool::decode(descriptor().as_slice()).expect("the descriptor pool")
}
