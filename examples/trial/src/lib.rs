//! Эталонная служба: контракт, модули и сборка. Бинарная цель собирает их вместе.

/// Глобальный аллокатор эталонной службы при сборке с mimalloc.
#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

pub mod api;
pub mod contract;
pub mod storage;
pub mod worker;
