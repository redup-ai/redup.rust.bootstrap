//! Контракты состояния службы: здоровье модуля, зависимость от соседа и зонд.
//!
//! Состояние модуля — это фаза и список проблем; работа с непустым списком — деградация, а не
//! отдельная фаза. Модуль сообщает состояние дескриптором [`Health`], а за соседями следят
//! зависимости с зондами. Ядро платформы — крейт `redup-bootstrap` — собирает модули в инстанс,
//! запускает зонды и агрегирует состояние.
//!
//! ```
//! use redup_abstractions::{DependencyRole, Health, Phase};
//! # async fn demo(dependency: &redup_abstractions::Dependency) {
//! let health = Health::new();
//! health.track(dependency, DependencyRole::Critical);
//! health.set(Phase::Serving);
//! // Пока критическая зависимость не готова, модуль остаётся в Starting.
//! assert_eq!(health.snapshot().phase(), Phase::Starting);
//! # }
//! ```

#![deny(missing_docs)]
#![forbid(unsafe_code)]

mod dependency;
mod dependency_activity;
mod dependency_info;
mod dependency_role;
mod dependency_state;
mod health;
mod health_snapshot;
mod observation;
mod phase;
mod probe;
mod problem;

pub use crate::dependency::Dependency;
pub use crate::dependency_activity::DependencyActivity;
pub use crate::dependency_info::DependencyInfo;
pub use crate::dependency_role::DependencyRole;
pub use crate::dependency_state::DependencyState;
pub use crate::health::Health;
pub use crate::health_snapshot::HealthSnapshot;
pub use crate::observation::Observation;
pub use crate::phase::Phase;
pub use crate::probe::{Attempt, Probe, ProbeSettings};
pub use crate::problem::Problem;
