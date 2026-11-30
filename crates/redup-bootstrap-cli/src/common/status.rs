//! Имена состояний и уровней для вывода.

use redup_bootstrap_grpc::contracts::grpc::health::v1::health_check_response::ServingStatus;

/// Имя состояния здоровья.
pub(crate) fn serving_status(status: i32) -> &'static str {
    match ServingStatus::try_from(status) {
        Ok(ServingStatus::Serving) => "Serving",
        Ok(ServingStatus::NotServing) => "NotServing",
        Ok(ServingStatus::ServiceUnknown) => "ServiceUnknown",
        Ok(ServingStatus::Unknown) | Err(_) => "Unknown",
    }
}
