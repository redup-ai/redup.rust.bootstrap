// Манифесты методов: аутентификация и инструменты MCP.
// Файл создан сборкой из proto-файлов; правки будут потеряны.

/// Манифесты служб пакета.
pub mod manifests {
    /// Манифесты службы `StubService`.
    pub mod stub_service {
        /// Маркеры аутентификации методов.
        pub const AUTH: &[::redup_stubgen_runtime::AuthMarker] = &[
            ::redup_stubgen_runtime::AuthMarker {
                method: "/stubgen.markers.v1.StubService/Ping",
                kind: ::redup_stubgen_runtime::AuthKind::Anonymous,
            },
            ::redup_stubgen_runtime::AuthMarker {
                method: "/stubgen.markers.v1.StubService/Probe",
                kind: ::redup_stubgen_runtime::AuthKind::Optional,
            },
            ::redup_stubgen_runtime::AuthMarker {
                method: "/stubgen.markers.v1.StubService/Delete",
                kind: ::redup_stubgen_runtime::AuthKind::StepUp,
            },
        ];

        /// Инструменты MCP.
        pub const TOOLS: &[::redup_stubgen_runtime::Tool] = &[
            ::redup_stubgen_runtime::Tool {
                name: "fetch_record",
                description: "Return the record by its identifier.",
                method: "/stubgen.markers.v1.StubService/Get",
                request: ".stubgen.markers.v1.Record",
                params: &[
                    ::redup_stubgen_runtime::ToolParam {
                        name: "id",
                        description: "Record identifier.",
                        kind: ::redup_stubgen_runtime::ParamKind::String,
                        repeated: false,
                    },
                    ::redup_stubgen_runtime::ToolParam {
                        name: "parents",
                        description: "Parent record identifiers.",
                        kind: ::redup_stubgen_runtime::ParamKind::String,
                        repeated: true,
                    },
                    ::redup_stubgen_runtime::ToolParam {
                        name: "digest",
                        description: "Content digest. (128-bit hexadecimal string)",
                        kind: ::redup_stubgen_runtime::ParamKind::String,
                        repeated: false,
                    },
                    ::redup_stubgen_runtime::ToolParam {
                        name: "digests",
                        description: "Part digests. (128-bit hexadecimal string)",
                        kind: ::redup_stubgen_runtime::ParamKind::String,
                        repeated: true,
                    },
                    ::redup_stubgen_runtime::ToolParam {
                        name: "raw_digest",
                        description: "Raw content digest. (128-bit hexadecimal string)",
                        kind: ::redup_stubgen_runtime::ParamKind::String,
                        repeated: false,
                    },
                    ::redup_stubgen_runtime::ToolParam {
                        name: "mode",
                        description: "Record mode.",
                        kind: ::redup_stubgen_runtime::ParamKind::Enum(".stubgen.markers.v1.Mode"),
                        repeated: false,
                    },
                ],
                idempotency: ::redup_stubgen_runtime::Idempotency::NoSideEffects,
            },
            ::redup_stubgen_runtime::Tool {
                name: "stub_list",
                description: "Return the records selected by the filter.",
                method: "/stubgen.markers.v1.StubService/List",
                request: ".stubgen.markers.v1.ListRequest",
                params: &[
                    ::redup_stubgen_runtime::ToolParam {
                        name: "request",
                        description: "List request: a nested field forbids flattening.",
                        kind: ::redup_stubgen_runtime::ParamKind::Message(".stubgen.markers.v1.ListRequest"),
                        repeated: false,
                    },
                ],
                idempotency: ::redup_stubgen_runtime::Idempotency::Idempotent,
            },
            ::redup_stubgen_runtime::Tool {
                name: "list_services",
                description: "List the service names.",
                method: "/stubgen.markers.v1.StubService/Services",
                request: ".google.protobuf.Empty",
                params: &[],
                idempotency: ::redup_stubgen_runtime::Idempotency::Unknown,
            },
        ];

    }

}
