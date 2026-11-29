// Аксессоры маркеров и битовые маски контракта.
// Файл создан сборкой из proto-файлов; правки будут потеряны.

::redup_stubgen_runtime::bitflags! {
    /// Битовая маска перечисления `Mode`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct ModeFlags: i32 {
        /// Значение `MODE_READ`.
        const READ = 1;
        /// Значение `MODE_WRITE`.
        const WRITE = 2;
        /// Значение `MODE_ALL`.
        const ALL = 3;
        /// Значение `MODE_EVERYTHING`.
        const EVERYTHING = -1;
    }
}

impl ModeFlags {
    /// Маска из значения поля перечисления.
    pub fn from_value(value: i32) -> Self {
        Self::from_bits_truncate(value)
    }

    /// Значение поля перечисления.
    pub fn to_value(self) -> i32 {
        self.bits()
    }
}

impl Mode {
    /// Битовая маска значения.
    pub fn flags(self) -> ModeFlags {
        ModeFlags::from_value(self as i32)
    }
}

impl Record {
    /// Идентификатор из поля `id`: пустое значение — отсутствие.
    pub fn id_uuid(
        &self,
    ) -> ::core::result::Result<::core::option::Option<::redup_stubgen_runtime::Uuid>, ::redup_stubgen_runtime::MarkerError> {
        ::redup_stubgen_runtime::guid_from_text(&self.id)
    }
    /// Записать идентификатор в поле `id`.
    pub fn set_id_uuid(
        &mut self,
        value: ::core::option::Option<::redup_stubgen_runtime::Uuid>,
    ) {
        self.id = ::redup_stubgen_runtime::guid_to_text(value);
    }

    /// Идентификаторы из поля `parents`.
    pub fn parents_uuids(
        &self,
    ) -> ::core::result::Result<::prost::alloc::vec::Vec<::redup_stubgen_runtime::Uuid>, ::redup_stubgen_runtime::MarkerError> {
        self.parents
            .iter()
            .map(|value| {
                ::redup_stubgen_runtime::guid_from_text(value)?
                    .ok_or_else(|| ::redup_stubgen_runtime::MarkerError::Guid(value.clone()))
            })
            .collect()
    }
    /// Записать идентификаторы в поле `parents`.
    pub fn set_parents_uuids(
        &mut self,
        values: &[::redup_stubgen_runtime::Uuid],
    ) {
        self.parents = values.iter().map(|value| value.to_string()).collect();
    }

    /// Отпечаток из поля `digest`.
    pub fn digest_hash(
        &self,
    ) -> ::core::result::Result<::core::option::Option<::redup_stubgen_runtime::Hash128>, ::redup_stubgen_runtime::MarkerError> {
        match &self.digest {
            ::core::option::Option::Some(value) => ::core::result::Result::map(
                ::redup_stubgen_runtime::hash_from_text(value),
                ::core::option::Option::Some,
            ),
            ::core::option::Option::None => ::core::result::Result::Ok(::core::option::Option::None),
        }
    }
    /// Записать отпечаток в поле `digest`.
    pub fn set_digest_hash(
        &mut self,
        value: ::core::option::Option<::redup_stubgen_runtime::Hash128>,
    ) {
        self.digest = value.map(|value| { ::redup_stubgen_runtime::hash_to_text(value) });
    }

    /// Отпечатки из поля `digests`.
    pub fn digests_hashes(
        &self,
    ) -> ::core::result::Result<::prost::alloc::vec::Vec<::redup_stubgen_runtime::Hash128>, ::redup_stubgen_runtime::MarkerError> {
        self.digests
            .iter()
            .map(|value| ::redup_stubgen_runtime::hash_from_text(value))
            .collect()
    }
    /// Записать отпечатки в поле `digests`.
    pub fn set_digests_hashes(
        &mut self,
        values: &[::redup_stubgen_runtime::Hash128],
    ) {
        self.digests = values.iter().map(|value| ::redup_stubgen_runtime::hash_to_text(*value)).collect();
    }

    /// Отпечаток из поля `raw_digest`.
    pub fn raw_digest_hash(
        &self,
    ) -> ::core::result::Result<::redup_stubgen_runtime::Hash128, ::redup_stubgen_runtime::MarkerError> {
        ::redup_stubgen_runtime::hash_from_bytes(&self.raw_digest)
    }
    /// Записать отпечаток в поле `raw_digest`.
    pub fn set_raw_digest_hash(
        &mut self,
        value: ::redup_stubgen_runtime::Hash128,
    ) {
        self.raw_digest = ::redup_stubgen_runtime::hash_to_bytes(value).to_vec();
    }

}

impl ::redup_stubgen_runtime::Dense for Record {}

