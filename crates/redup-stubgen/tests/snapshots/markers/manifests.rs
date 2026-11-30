// Манифесты методов: аутентификация, инструменты MCP и разметка моделей.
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
                response: ".stubgen.markers.v1.Record",
                params: &[
                    ::redup_stubgen_runtime::ToolParam {
                        name: "id",
                        description: "Record identifier.",
                        kind: ::redup_stubgen_runtime::ParamKind::Guid,
                        repeated: false,
                    },
                    ::redup_stubgen_runtime::ToolParam {
                        name: "parents",
                        description: "Parent record identifiers.",
                        kind: ::redup_stubgen_runtime::ParamKind::Guid,
                        repeated: true,
                    },
                    ::redup_stubgen_runtime::ToolParam {
                        name: "digest",
                        description: "Content digest. (128-bit hexadecimal string)",
                        kind: ::redup_stubgen_runtime::ParamKind::Hash128,
                        repeated: false,
                    },
                    ::redup_stubgen_runtime::ToolParam {
                        name: "digests",
                        description: "Part digests. (128-bit hexadecimal string)",
                        kind: ::redup_stubgen_runtime::ParamKind::Hash128,
                        repeated: true,
                    },
                    ::redup_stubgen_runtime::ToolParam {
                        name: "raw_digest",
                        description: "Raw content digest. (128-bit hexadecimal string)",
                        kind: ::redup_stubgen_runtime::ParamKind::Hash128,
                        repeated: false,
                    },
                    ::redup_stubgen_runtime::ToolParam {
                        name: "mode",
                        description: "Record mode.",
                        kind: ::redup_stubgen_runtime::ParamKind::Enum(".stubgen.markers.v1.Mode"),
                        repeated: false,
                    },
                ],
                flattened: true,
                idempotency: ::redup_stubgen_runtime::Idempotency::NoSideEffects,
            },
            ::redup_stubgen_runtime::Tool {
                name: "stub_list",
                description: "Return the records selected by the filter.",
                method: "/stubgen.markers.v1.StubService/List",
                request: ".stubgen.markers.v1.ListRequest",
                response: ".stubgen.markers.v1.ListResponse",
                params: &[
                    ::redup_stubgen_runtime::ToolParam {
                        name: "request",
                        description: "List request: a nested field forbids flattening.",
                        kind: ::redup_stubgen_runtime::ParamKind::Message(".stubgen.markers.v1.ListRequest"),
                        repeated: false,
                    },
                ],
                flattened: false,
                idempotency: ::redup_stubgen_runtime::Idempotency::Idempotent,
            },
            ::redup_stubgen_runtime::Tool {
                name: "list_services",
                description: "List the service names.",
                method: "/stubgen.markers.v1.StubService/Services",
                request: ".google.protobuf.Empty",
                response: ".stubgen.markers.v1.ListResponse",
                params: &[],
                flattened: true,
                idempotency: ::redup_stubgen_runtime::Idempotency::Unknown,
            },
        ];

    }

    /// Поля моделей с разметкой `[guid]` и `[hash128]`.
    pub const FIELD_FORMATS: &[::redup_stubgen_runtime::FieldFormat] = &[
        ::redup_stubgen_runtime::FieldFormat {
            message: ".stubgen.markers.v1.Record",
            field: "id",
            format: ::redup_stubgen_runtime::FieldFormatKind::Guid,
        },
        ::redup_stubgen_runtime::FieldFormat {
            message: ".stubgen.markers.v1.Record",
            field: "parents",
            format: ::redup_stubgen_runtime::FieldFormatKind::Guid,
        },
        ::redup_stubgen_runtime::FieldFormat {
            message: ".stubgen.markers.v1.Record",
            field: "digest",
            format: ::redup_stubgen_runtime::FieldFormatKind::Hash128,
        },
        ::redup_stubgen_runtime::FieldFormat {
            message: ".stubgen.markers.v1.Record",
            field: "digests",
            format: ::redup_stubgen_runtime::FieldFormatKind::Hash128,
        },
        ::redup_stubgen_runtime::FieldFormat {
            message: ".stubgen.markers.v1.Record",
            field: "raw_digest",
            format: ::redup_stubgen_runtime::FieldFormatKind::Hash128,
        },
    ];
}
