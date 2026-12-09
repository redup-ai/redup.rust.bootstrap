// Сообщения, клиенты, серверы и маркеры контрактов.
// Файл создан сборкой из proto-файлов; правки будут потеряны.

/// Пакет `stubgen`.
#[allow(missing_docs, unreachable_pub, clippy::all, non_upper_case_globals)]
pub mod stubgen {
    /// Пакет `stubgen.markers`.
    #[allow(missing_docs, unreachable_pub, clippy::all, non_upper_case_globals)]
    pub mod markers {
        /// Пакет `stubgen.markers.v1`.
        #[allow(missing_docs, unreachable_pub, clippy::all, non_upper_case_globals)]
        pub mod v1 {
            include!(concat!(env!("OUT_DIR"), "/stubgen.markers.v1.rs"));
            include!(concat!(env!("OUT_DIR"), "/stubgen.markers.v1.markers.rs"));
            include!(concat!(env!("OUT_DIR"), "/stubgen.markers.v1.manifests.rs"));
            include!(concat!(env!("OUT_DIR"), "/stubgen.markers.v1.clients.rs"));
            include!(concat!(env!("OUT_DIR"), "/stubgen.markers.v1.services.rs"));
        }

    }

}

// Пакет единственный: его содержимое доступно сразу.
pub use self::stubgen::markers::v1::*;
