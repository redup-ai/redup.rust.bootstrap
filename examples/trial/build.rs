//! Кодогенерация контракта эталонной службы.

#![allow(clippy::expect_used)]

use std::path::PathBuf;

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("the crate directory"));
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("the output directory"));
    let proto = root.join("proto/trial.proto");
    let protoc = protoc_bin_vendored::protoc_bin_path().expect("the vendored protoc");
    let include = protoc_bin_vendored::include_path().expect("the protoc includes");
    let mut config = prost_build::Config::new();
    config.protoc_executable(protoc);
    tonic_prost_build::configure()
        .build_client(true)
        .build_server(true)
        .file_descriptor_set_path(out.join("trial.bin"))
        .compile_with_config(
            config,
            std::slice::from_ref(&proto),
            &[root.join("proto"), include],
        )
        .expect("the trial contract is generated");
    println!("cargo:rerun-if-changed={}", proto.display());
}
