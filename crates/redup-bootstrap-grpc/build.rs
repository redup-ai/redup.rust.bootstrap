//! Кодогенерация контрактов gRPC платформы.

#![allow(clippy::expect_used)]

fn main() {
    redup_stubgen::Config::new()
        .files([
            "proto/redup/bootstrap/v1/info.proto",
            "proto/redup/bootstrap/v1/control.proto",
            "proto/redup/bootstrap/v1/metrics.proto",
            "proto/grpc/health/v1/health.proto",
        ])
        .includes(["proto"])
        .grpc_crate("crate")
        .run()
        .expect("the contracts are generated");
}
