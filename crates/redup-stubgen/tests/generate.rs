//! Сквозные проверки генератора: маркеры, манифесты, JSON-проекция и диагностики.

#![allow(clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};

use redup_stubgen::{Config, Diagnostic, Error, Severity};

/// Каталог с proto-файлами проверок.
fn proto(name: &str) -> String {
    format!("tests/proto/{name}")
}

/// Настройка генерации в каталог `out`.
fn config(out: &Path, file: &str) -> Config {
    Config::new()
        .files([proto(file)])
        .includes(["tests/proto"])
        .manifest_dir(env!("CARGO_MANIFEST_DIR"))
        .out_dir(out)
        .grpc_crate("redup_bootstrap_grpc")
}

/// Генерирует код и возвращает каталог и предупреждения.
fn generate(file: &str) -> (tempfile::TempDir, Result<Vec<Diagnostic>, Error>) {
    let out = tempfile::tempdir().expect("the temporary directory");
    let result = config(out.path(), file).generate();
    (out, result)
}

/// Читает сгенерированный файл.
fn read(out: &Path, name: &str) -> String {
    fs::read_to_string(out.join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

#[test]
fn markers_are_generated() {
    let (out, result) = generate("markers.proto");
    let warnings = result.expect("the contract is generated");
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");

    let module = read(out.path(), "contracts.rs");
    assert!(module.contains("pub mod stubgen {"));
    assert!(module.contains("pub mod markers {"));
    assert!(module.contains("pub mod v1 {"));
    assert!(module.contains("include!(concat!(env!(\"OUT_DIR\"), \"/stubgen.markers.v1.rs\"));"));
    assert!(module.contains("pub use self::stubgen::markers::v1::*;"));

    let services = read(out.path(), "stubgen.markers.v1.services.rs");
    assert!(services.contains(
        "impl<T> ::redup_bootstrap_grpc::GrpcService for stub_service_server::StubServiceServer<T>"
    ));
    assert!(services.contains("\"/stubgen.markers.v1.StubService/Get\""));
    assert!(services.contains("::redup_bootstrap_grpc::CallKind::Unary"));
    assert!(services.contains("::redup_bootstrap_grpc::CallKind::ServerStreaming"));
    assert!(services.contains("const DESCRIPTORS: &'static [u8] = self::DESCRIPTORS;"));
    assert!(services.contains(
        "fn configure_limits(self, limits: &::redup_bootstrap_grpc::MessageLimits) -> Self"
    ));
    assert!(services.contains(".max_decoding_message_size(limits.max_receive_message_size())"));
    assert!(services.contains(".max_encoding_message_size(limits.max_send_message_size())"));

    let clients = read(out.path(), "stubgen.markers.v1.clients.rs");
    assert!(clients.contains(
        "impl ::redup_bootstrap_grpc::CompressionClient for stub_service_client::StubServiceClient<tonic::transport::Channel>"
    ));
    assert!(clients.contains(
        "fn configure(self, compression: &::redup_bootstrap_grpc::CompressionSettings) -> Self"
    ));
    assert!(clients.contains(".accept_compressed(tonic::codec::CompressionEncoding::Gzip)"));
    assert!(clients.contains(".accept_compressed(tonic::codec::CompressionEncoding::Deflate)"));
    assert!(clients.contains(".send_compressed(tonic::codec::CompressionEncoding::Gzip)"));

    let generated = read(out.path(), "stubgen.markers.v1.rs");
    assert!(generated.contains("pub raw_digest: ::prost::alloc::vec::Vec<u8>"));

    let markers = read(out.path(), "stubgen.markers.v1.markers.rs");
    assert!(markers.contains(".to_vec()"));
    assert!(markers.contains("impl Record {"));
    assert!(markers.contains("pub fn id_uuid("));
    assert!(markers.contains("pub fn parents_uuids("));
    assert!(markers.contains("pub fn digest_hash("));
    assert!(markers.contains("pub fn digests_hashes("));
    assert!(markers.contains("pub fn raw_digest_hash("));
    assert!(markers.contains("impl ::redup_stubgen_runtime::Dense for Record {}"));
    assert!(markers.contains("pub struct ModeFlags: i32 {"));
    assert!(markers.contains("const READ = 1;"));
    assert!(markers.contains("const ALL = 3;"));
    assert!(markers.contains("const EVERYTHING = -1;"));
    assert!(markers.contains("impl Mode {"));

    let manifests = read(out.path(), "stubgen.markers.v1.manifests.rs");
    assert!(manifests.contains("::redup_stubgen_runtime::AuthKind::Anonymous"));
    assert!(manifests.contains("name: \"fetch_record\""));
    assert!(manifests.contains("name: \"stub_list\""));
    assert!(manifests.contains("name: \"list_services\""));
    assert!(manifests.contains("params: &[],"));
    assert!(manifests.contains("name: \"id\""), "{manifests}");
    assert!(manifests.contains("repeated: true"));
    assert!(manifests.contains("128-bit hexadecimal string"));
    assert!(manifests.contains("::redup_stubgen_runtime::Idempotency::NoSideEffects"));
    assert!(manifests.contains("::redup_stubgen_runtime::Idempotency::Idempotent"));
    assert!(manifests.contains("ParamKind::Message(\".stubgen.markers.v1.ListRequest\")"));
    assert!(manifests.contains("List request: a nested field forbids flattening."));

    snapshot(&module, "markers/contracts.rs");
    snapshot(&services, "markers/services.rs");
    snapshot(&clients, "markers/clients.rs");
    snapshot(&markers, "markers/markers.rs");
    snapshot(&manifests, "markers/manifests.rs");
}

#[test]
fn field_names_are_snake_case_like_prost() {
    let (out, result) = generate("field_names.proto");
    let warnings = result.expect("the contract is generated");
    assert!(
        warnings
            .iter()
            .all(|warning| warning.code == "SG0103" && warning.severity == Severity::Warning),
        "unexpected diagnostics: {warnings:?}"
    );
    assert_eq!(warnings.len(), 5, "{warnings:?}");

    let generated = read(out.path(), "stubgen.field_names.v1.rs");
    assert!(generated.contains("pub doc_id:"), "{generated}");
    assert!(generated.contains("pub content_hash:"), "{generated}");

    let markers = read(out.path(), "stubgen.field_names.v1.markers.rs");
    for accessor in [
        "pub fn doc_id_uuid(",
        "pub fn parent_ids_uuids(",
        "pub fn content_hash_hash(",
        "pub fn part_hashes_hashes(",
    ] {
        assert!(markers.contains(accessor), "missing {accessor}: {markers}");
    }
    assert!(markers.contains("self.doc_id"), "{markers}");
    assert!(markers.contains("self.content_hash"), "{markers}");
    assert!(!markers.contains("self.DocId"), "{markers}");
    assert!(
        markers.contains("impl ::redup_stubgen_runtime::Dense for Record {}"),
        "{markers}"
    );
    assert!(markers.contains("pub struct ModeFlags: i32 {"), "{markers}");
}

#[test]
fn diagnostics_stop_generation() {
    let (out, result) = generate("diagnostics.proto");
    let error = result.expect_err("the contract is rejected");
    let codes: Vec<&str> = error
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code)
        .collect();
    for code in [
        "SG0101", "SG0104", "SG0105", "SG0106", "SG0108", "SG0109", "SG0110",
    ] {
        assert!(codes.contains(&code), "missing {code}: {codes:?}\n{error}");
    }
    assert!(
        error
            .to_string()
            .contains("the tag [guidd] looks like the [guid] marker")
    );
    assert!(error.to_string().contains("two authentication markers"));
    assert!(!out.path().join("contracts.rs").exists());
}

#[test]
fn warnings_do_not_stop_generation() {
    let (out, result) = generate("warnings.proto");
    let warnings = result.expect("the contract is generated");
    let codes: Vec<&str> = warnings.iter().map(|diagnostic| diagnostic.code).collect();
    assert!(codes.contains(&"SG0103"), "{codes:?}");
    assert!(codes.contains(&"SG0107"), "{codes:?}");
    assert!(
        warnings
            .iter()
            .all(|warning| warning.severity == Severity::Warning)
    );
    let manifests = read(out.path(), "stubgen.warnings.v1.manifests.rs");
    assert!(manifests.contains("name: \"no_comment\""));
    assert!(manifests.contains("description: \"\","));
}

#[test]
fn bytes_mode_uses_the_shared_buffer_type() {
    let out = tempfile::tempdir().expect("the temporary directory");
    let result = config(out.path(), "markers.proto").bytes(true).generate();
    result.expect("the contract is generated");
    let generated = read(out.path(), "stubgen.markers.v1.rs");
    assert!(
        generated.contains("pub raw_digest: ::prost::bytes::Bytes"),
        "{generated}"
    );
    let markers = read(out.path(), "stubgen.markers.v1.markers.rs");
    assert!(markers.contains("::prost::bytes::Bytes::copy_from_slice"));
    assert!(!markers.contains(".to_vec()"));
}

#[test]
fn google_api_annotations_are_found_in_the_bundled_includes() {
    let (out, result) = generate("annotations.proto");
    result.expect("the contract is generated");
    assert!(out.path().join("contracts.rs").exists());
}

#[test]
fn json_projection_is_written() {
    let out = tempfile::tempdir().expect("the temporary directory");
    let result = config(out.path(), "markers.proto").json(true).generate();
    result.expect("the contract is generated");
    let serde = read(out.path(), "stubgen.markers.v1.serde.rs");
    assert!(serde.contains("Serialize"));
    assert!(serde.contains("Deserialize"));
}

#[test]
fn well_known_types_are_generated_locally() {
    let out = tempfile::tempdir().expect("the temporary directory");
    let result = config(out.path(), "wkt.proto")
        .well_known_types(true)
        .generate();
    let warnings = result.expect("the contract is generated");
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");

    let well_known = read(out.path(), "google.protobuf.rs");
    assert!(well_known.contains("pub struct BoolValue"), "{well_known}");
    assert!(
        well_known.contains("pub struct StringValue"),
        "{well_known}"
    );

    let module = read(out.path(), "contracts.rs");
    assert!(module.contains("pub mod google {"), "{module}");
    assert!(module.contains("pub mod protobuf {"), "{module}");
    assert!(
        module.contains("include!(concat!(env!(\"OUT_DIR\"), \"/google.protobuf.rs\"));"),
        "{module}"
    );

    let generated = read(out.path(), "stubgen.wkt.v1.rs");
    assert!(
        generated.contains("google::protobuf::BoolValue"),
        "{generated}"
    );
    assert!(!generated.contains("super::bool"), "{generated}");
    assert!(
        generated.contains("google::protobuf::StringValue"),
        "{generated}"
    );

    // Известные типы не получают маркеров, манифестов и служб: это чужой пакет.
    for leaf in [
        "google.protobuf.markers.rs",
        "google.protobuf.manifests.rs",
        "google.protobuf.services.rs",
    ] {
        assert!(!out.path().join(leaf).exists(), "{leaf} is written");
    }
}

#[test]
fn well_known_scalar_in_rpc_is_reported() {
    let (out, result) = generate("wkt.proto");
    let error = result.expect_err("the contract is rejected");
    let codes: Vec<&str> = error
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code)
        .collect();
    assert!(codes.contains(&"SG0113"), "{codes:?}\n{error}");
    assert!(
        error.to_string().contains("enable well_known_types"),
        "{error}"
    );
    assert!(!out.path().join("contracts.rs").exists());
}

#[test]
fn json_projection_accepts_well_known_signatures() {
    let out = tempfile::tempdir().expect("the temporary directory");
    let result = config(out.path(), "wkt.proto").json(true).generate();
    result.expect("the contract is generated");
    let generated = read(out.path(), "stubgen.wkt.v1.rs");
    assert!(
        generated.contains("::pbjson_types::BoolValue"),
        "{generated}"
    );
}

#[test]
fn routes_and_openapi_are_written() {
    let (out, result) = generate("annotations.proto");
    result.expect("the contract is generated");
    let services = read(out.path(), "stubgen.annotations.v1.services.rs");
    assert!(services.contains("const ROUTES"), "{services}");
    assert!(services.contains("\"/v1/values/{id}\""), "{services}");
    assert!(services.contains("const OPENAPI"), "{services}");
    assert!(
        services.contains("stubgen.annotations.v1.openapi.json"),
        "{services}"
    );
    let document = read(out.path(), "stubgen.annotations.v1.openapi.json");
    let value: serde_json::Value = serde_json::from_str(&document).expect("valid JSON");
    assert_eq!(value["openapi"], "3.1.0");
    assert!(value["paths"]["/v1/values/{id}"]["get"].is_object());
    assert!(value["components"]["schemas"]["stubgen.annotations.v1.GetResponse"].is_object());
    assert_eq!(
        value["paths"]["/v1/values"]["post"]["requestBody"]["content"]["application/json"]["schema"]
            ["$ref"],
        "#/components/schemas/stubgen.annotations.v1.CreateRequest"
    );
    assert!(
        value["components"]["schemas"]["stubgen.annotations.v1.CreateRequest"].is_object(),
        "{document}"
    );
    assert_refs_resolve(&value);
}

/// Проверяет, что каждая ссылка `$ref` указывает на зарегистрированную схему.
fn assert_refs_resolve(document: &serde_json::Value) {
    let schemas = document["components"]["schemas"]
        .as_object()
        .expect("the component schemas");
    let mut references = Vec::new();
    collect_refs(document, &mut references);
    for reference in references {
        let name = reference
            .strip_prefix("#/components/schemas/")
            .unwrap_or_else(|| panic!("unexpected $ref form: {reference}"));
        assert!(
            schemas.contains_key(name),
            "unresolved $ref {reference} in {document}"
        );
    }
}

/// Собирает значения `$ref` рекурсивно.
fn collect_refs(value: &serde_json::Value, references: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(object) => {
            for (key, item) in object {
                if key == "$ref" {
                    if let Some(reference) = item.as_str() {
                        references.push(reference.to_owned());
                    }
                } else {
                    collect_refs(item, references);
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                collect_refs(item, references);
            }
        }
        _ => {}
    }
}

#[test]
fn unsupported_transcoding_is_reported() {
    let (_, result) = generate("transcoding_invalid.proto");
    let error = result.expect_err("the contract is rejected");
    let codes: Vec<&str> = error
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code)
        .collect();
    assert!(codes.contains(&"SG0111"), "{codes:?}\n{error}");
    assert!(codes.contains(&"SG0112"), "{codes:?}\n{error}");
}

/// Сравнивает сгенерированный текст с эталоном; `UPDATE_SNAPSHOTS=1` перезаписывает его.
fn snapshot(actual: &str, name: &str) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/snapshots")
        .join(name);
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("the snapshot directory");
        }
        fs::write(&path, actual).expect("the snapshot is written");
        return;
    }
    let expected = fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "the snapshot '{}' is missing ({error}); run UPDATE_SNAPSHOTS=1 cargo test -p redup-stubgen",
            path.display()
        )
    });
    assert_eq!(actual, expected, "the snapshot '{name}' differs");
}
