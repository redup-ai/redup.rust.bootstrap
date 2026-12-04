//! Память процесса: аллокатор, предел контейнера и занятие памяти до него.
//!
//! - [`tuning`] — порог mmap системного glibc (2 МиБ, если не задана `MALLOC_MMAP_THRESHOLD_`)
//!   или выбор mimalloc;
//! - [`trim`] — возврат неиспользуемой памяти операционной системе (`malloc_trim` или `mi_collect`);
//! - [`container_limit`] — предел памяти контейнера по данным cgroup;
//! - [`resident_bytes`] — резидентная память процесса;
//! - [`inflate`] — занятие памяти до заданного предела.
//!
//! При нехватке памяти, которую не исправить, служба перестаёт быть готовой, останавливает
//! модули и занимает память до предела контейнера — ядро снимает процесс, и статус его
//! завершения сообщает автоскейлеру, что памяти нужно больше. Без предела контейнера процесс
//! завершается сам с кодом 137: занимать память до отказа узла нельзя.

mod container_limit;
mod inflate;
mod resident_bytes;
mod trim;
mod tuning;

pub(crate) use container_limit::container_limit;
pub(crate) use inflate::inflate;
pub(crate) use resident_bytes::resident_bytes;
pub(crate) use trim::trim;
pub(crate) use tuning::tune;
