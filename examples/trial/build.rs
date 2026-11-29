//! Кодогенерация контракта эталонной службы.

#![allow(clippy::expect_used)]

fn main() {
    redup_stubgen::Config::new()
        .files(["proto/trial.proto"])
        .includes(["proto"])
        .grpc_crate("redup_bootstrap::grpc")
        .run()
        .expect("the trial contract is generated");
}
