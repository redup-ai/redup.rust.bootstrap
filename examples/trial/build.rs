//! Кодогенерация контракта эталонной службы.

#![allow(clippy::expect_used)]

use std::path::PathBuf;

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("the crate directory"));
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("the output directory"));
    let proto = root.join("proto/trial.proto");
    tonic_prost_build::configure()
        .build_client(true)
        .build_server(true)
        .file_descriptor_set_path(out.join("trial.bin"))
        .compile_protos(std::slice::from_ref(&proto), &[root.join("proto")])
        .expect("the trial contract is generated");
    println!("cargo:rerun-if-changed={}", proto.display());
}
