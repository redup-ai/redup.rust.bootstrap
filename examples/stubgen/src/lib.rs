//! Пример контракта, собранного помощником кодогенерации.
//!
//! Сборка примера доказывает, что сгенерированные сообщения, клиенты, серверы, аксессоры
//! маркеров, битовые маски и манифесты собираются вместе с исполнительной частью.

/// Сгенерированный контракт `stubgen.example.v1`.
pub mod contracts {
    #![allow(missing_docs, unreachable_pub, clippy::all, non_upper_case_globals)]
    include!(concat!(env!("OUT_DIR"), "/contracts.rs"));
}

/// Сгенерированный контракт `stubgen.wkt.v1` с известными типами `google.protobuf`.
pub mod wkt_contracts {
    #![allow(missing_docs, unreachable_pub, clippy::all, non_upper_case_globals)]
    include!(concat!(env!("OUT_DIR"), "/wkt.rs"));
}
