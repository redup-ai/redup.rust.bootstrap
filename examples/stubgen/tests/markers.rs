//! Сгенерированные аксессоры, маски и манифесты собираются и работают.

use redup_stubgen_runtime::{Dense, Hash128, Uuid};
use stubgen_example::contracts::{
    Mode, ModeFlags, Record, example_service_server::ExampleServiceServer, manifests,
};

/// Проверяет, что сообщение помечено `[dense]`.
fn assert_dense<T: Dense>() {}

#[test]
fn guid_accessors_round_trip() {
    let uuid = Uuid::parse_str("3f2504e0-4f89-41d3-9a0c-0305e82c3301").expect("the uuid");
    let parent = Uuid::parse_str("00000000-0000-0000-0000-000000000001").expect("the uuid");
    let mut record = Record::default();
    record.set_id_uuid(Some(uuid));
    record.set_parents_uuids(&[parent]);
    assert_eq!(record.id_uuid(), Ok(Some(uuid)));
    assert_eq!(record.parents_uuids(), Ok(vec![parent]));
    record.set_id_uuid(None);
    assert_eq!(record.id_uuid(), Ok(None));
}

#[test]
fn hash_accessors_round_trip() {
    let hash: Hash128 = "3f2504e04f8941d39a0c0305e82c3301"
        .parse()
        .expect("the hash");
    let mut record = Record::default();
    record.set_digest_hash(Some(hash));
    record.set_raw_digest_hash(hash);
    assert_eq!(record.digest_hash(), Ok(Some(hash)));
    assert_eq!(record.raw_digest_hash(), Ok(hash));
    assert_eq!(
        record.digest.as_deref(),
        Some("3f2504e04f8941d39a0c0305e82c3301")
    );
    assert_eq!(&record.raw_digest[..], &hash.to_bytes()[..]);
}

#[test]
fn flags_convert_to_and_from_the_field_value() {
    let flags = ModeFlags::from_value(Mode::Read as i32);
    assert!(flags.contains(ModeFlags::READ));
    assert!(!flags.contains(ModeFlags::WRITE));
    assert_eq!(flags.to_value(), Mode::Read as i32);
    assert_eq!(Mode::Write.flags(), ModeFlags::WRITE);
    assert!(ModeFlags::ALL.contains(ModeFlags::READ));
    assert_eq!(ModeFlags::EVERYTHING.bits(), -1);
}

#[test]
fn dense_message_is_marked() {
    assert_dense::<Record>();
}

#[test]
fn manifests_describe_tools_and_auth() {
    let tools = manifests::example_service::TOOLS;
    assert_eq!(tools.len(), 1);
    let tool = &tools[0];
    assert_eq!(tool.name, "fetch_record");
    assert_eq!(tool.method, "/stubgen.example.v1.ExampleService/Get");
    assert_eq!(tool.request, ".stubgen.example.v1.Record");
    assert_eq!(tool.params.len(), 5);
    assert_eq!(tool.params[0].name, "id");
    assert!(tool.params[1].repeated);
    assert!(tool.description.starts_with("Return the record"));
    assert_eq!(
        tool.idempotency,
        redup_stubgen_runtime::Idempotency::NoSideEffects
    );
    let auth = manifests::example_service::AUTH;
    assert_eq!(auth.len(), 3);
    assert!(auth.iter().any(|marker| marker.method.ends_with("/Ping")));
    let _server = ExampleServiceServer::new(NoService);
}

/// Сервер без реализаций: методы отвечают UNIMPLEMENTED.
#[derive(Clone)]
struct NoService;

#[tonic::async_trait]
impl stubgen_example::contracts::example_service_server::ExampleService for NoService {}
