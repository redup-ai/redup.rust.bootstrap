//! Кодогенерация примера контракта.

#![allow(clippy::expect_used)]

fn main() {
    redup_stubgen::Config::new()
        .files(["proto/stubgen.example.v1.proto"])
        .includes(["proto"])
        .grpc_crate("redup_bootstrap_grpc")
        .bytes(true)
        .run()
        .expect("the example contract is generated");
    redup_stubgen::Config::new()
        .files(["proto/stubgen.wkt.v1.proto"])
        .includes(["proto"])
        .grpc_crate("redup_bootstrap_grpc")
        .descriptor_name("wkt.bin")
        .module_name("wkt.rs")
        .well_known_types(true)
        .run()
        .expect("the contract with well-known types is generated");
}
