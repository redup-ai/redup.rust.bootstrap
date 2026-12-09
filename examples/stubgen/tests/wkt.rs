//! Сгенерированный код с известными типами `google.protobuf` собирается и работает.

use stubgen_example::wkt_contracts::google::protobuf::BoolValue;
use stubgen_example::wkt_contracts::{IndexRequest, index_service_client::IndexServiceClient};

#[test]
fn wrapped_answer_is_a_message() {
    let answer = BoolValue { value: true };
    assert!(answer.value);
    assert!(!BoolValue::default().value);
    let _ = IndexRequest {
        doc_id: "doc".to_owned(),
    };
    let _ = std::any::type_name::<IndexServiceClient<tonic::transport::Channel>>();
}
