//! Здоровье модуля.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::watch;

use crate::dependency::Dependency;
use crate::dependency_role::DependencyRole;
use crate::dependency_state::DependencyState;
use crate::health_snapshot::HealthSnapshot;
use crate::phase::Phase;
use crate::problem::Problem;

/// Здоровье одного модуля: главная фаза, проблемы модуля и отслеживаемые зависимости.
///
/// Модуль получает дескриптор от строителя и сообщает состояние вызовами [`Health::set`],
/// [`Health::problem`] и [`Health::track`]. Итоговая фаза — наихудшая из главной фазы и вклада
/// критических зависимостей: пока такая зависимость не готова, модуль в `Starting`, когда она
/// недоступна — в `NotServing`. Информационная зависимость и зависимость, на которую модуль уже
/// не полагается, добавляет только проблему `dependency is <состояние>`.
///
/// Дескриптор копируется. Изменение состояния читатели получают из [`Health::subscribe`].
#[derive(Clone)]
pub struct Health {
    inner: Arc<Inner>,
}

struct Inner {
    state: Mutex<State>,
    snapshot: watch::Sender<HealthSnapshot>,
}

struct State {
    phase: Phase,
    problems: BTreeMap<String, String>,
    tracked: Vec<(Dependency, DependencyRole)>,
}

impl State {
    fn new() -> Self {
        Self {
            phase: Phase::Starting,
            problems: BTreeMap::new(),
            tracked: Vec::new(),
        }
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn recompute(&self) {
        let state = self.lock();
        let mut phase = state.phase;
        let mut problems: Vec<Problem> = state
            .problems
            .iter()
            .map(|(source, message)| Problem::new(source, message))
            .collect();
        for (dependency, role) in &state.tracked {
            let info = dependency.info();
            if info.state() == DependencyState::Up {
                continue;
            }
            let problem =
                Problem::new(dependency.name(), format!("dependency is {}", info.state()));
            if !problems.contains(&problem) {
                problems.push(problem);
            }
            if *role == DependencyRole::Critical && info.gating() {
                let contribution = if info.state() == DependencyState::Down {
                    Phase::NotServing
                } else {
                    Phase::Starting
                };
                phase = phase.max(contribution);
            }
        }
        let next = HealthSnapshot::new(phase, problems);
        self.snapshot.send_if_modified(|current| {
            if *current == next {
                false
            } else {
                *current = next;
                true
            }
        });
    }
}

impl Health {
    /// Здоровье модуля, который ещё не начал работу: фаза `Starting`.
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(State::new()),
                snapshot: watch::Sender::new(HealthSnapshot::new(Phase::Starting, Vec::new())),
            }),
        }
    }

    /// Задать главную фазу модуля.
    pub fn set(&self, phase: Phase) {
        self.inner.lock().phase = phase;
        self.inner.recompute();
    }

    /// Добавить или обновить проблему. Повторный вызов с тем же источником заменяет текст.
    pub fn problem(&self, source: impl Into<String>, message: impl Into<String>) {
        let source = source.into();
        self.inner.lock().problems.insert(source, message.into());
        self.inner.recompute();
    }

    /// Снять проблему, добавленную [`Health::problem`]. Проблемы зависимостей снимаются их состоянием.
    pub fn clear_problem(&self, source: &str) {
        if self.inner.lock().problems.remove(source).is_none() {
            return;
        }
        self.inner.recompute();
    }

    /// Полагаться на зависимость с указанной ролью. Повторный вызов для той же зависимости меняет роль.
    pub fn track(&self, dependency: &Dependency, role: DependencyRole) {
        let added = {
            let mut state = self.inner.lock();
            match state
                .tracked
                .iter_mut()
                .find(|(tracked, _)| tracked.is_same(dependency))
            {
                Some((_, current)) => {
                    *current = role;
                    false
                }
                None => {
                    state.tracked.push((dependency.clone(), role));
                    true
                }
            }
        };
        if added && tokio::runtime::Handle::try_current().is_ok() {
            let mut changes = dependency.subscribe();
            let inner = Arc::downgrade(&self.inner);
            tokio::spawn(async move {
                while changes.changed().await.is_ok() {
                    let Some(inner) = inner.upgrade() else {
                        break;
                    };
                    inner.recompute();
                }
            });
        }
        self.inner.recompute();
    }

    /// Состояние на момент чтения.
    pub fn snapshot(&self) -> HealthSnapshot {
        self.inner.recompute();
        self.inner.snapshot.borrow().clone()
    }

    /// Канал изменений состояния.
    pub fn subscribe(&self) -> watch::Receiver<HealthSnapshot> {
        self.inner.snapshot.subscribe()
    }
}

impl Default for Health {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::watch;

    use super::Health;
    use crate::dependency::Dependency;
    use crate::dependency_activity::DependencyActivity;
    use crate::dependency_info::DependencyInfo;
    use crate::dependency_role::DependencyRole;
    use crate::dependency_state::DependencyState;
    use crate::phase::Phase;

    /// Зависимость, состояние которой задаёт тест.
    struct Fake {
        sender: watch::Sender<DependencyInfo>,
        dependency: Dependency,
    }

    fn fake(name: &str, state: DependencyState, gating: bool) -> Fake {
        let info = DependencyInfo::new(state, DependencyActivity::Active, gating, None);
        let (sender, receiver) = watch::channel(info);
        Fake {
            sender,
            dependency: Dependency::new("Module", name, receiver),
        }
    }

    fn set(fake: &Fake, state: DependencyState, gating: bool) {
        let info = DependencyInfo::new(state, DependencyActivity::Active, gating, None);
        fake.sender.send_replace(info);
    }

    fn texts(health: &Health) -> Vec<String> {
        health
            .snapshot()
            .problems()
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn new_health_is_starting() {
        let health = Health::new();
        assert_eq!(health.snapshot().phase(), Phase::Starting);
        assert!(!health.snapshot().is_degraded());
    }

    #[test]
    fn critical_dependency_decides_phase() {
        for (state, gating, expected) in [
            (DependencyState::Pending, true, Phase::Starting),
            (DependencyState::Initializing, true, Phase::Starting),
            (DependencyState::Down, true, Phase::NotServing),
            (DependencyState::Pending, false, Phase::Serving),
            (DependencyState::Down, false, Phase::Serving),
            (DependencyState::Up, true, Phase::Serving),
        ] {
            let health = Health::new();
            health.set(Phase::Serving);
            let dependency = fake("pg", DependencyState::Up, true);
            health.track(&dependency.dependency, DependencyRole::Critical);
            set(&dependency, state, gating);
            assert_eq!(
                health.snapshot().phase(),
                expected,
                "state {state}, gating {gating}"
            );
            let problems = texts(&health);
            if state == DependencyState::Up {
                assert!(problems.is_empty(), "state {state}");
            } else {
                assert_eq!(
                    problems,
                    [format!("pg: dependency is {state}")],
                    "state {state}"
                );
            }
        }
    }

    #[test]
    fn informational_dependency_only_reports_problem() {
        let health = Health::new();
        health.set(Phase::Serving);
        let dependency = fake("cache", DependencyState::Down, true);
        health.track(&dependency.dependency, DependencyRole::Informational);
        let snapshot = health.snapshot();
        assert_eq!(snapshot.phase(), Phase::Serving);
        assert!(snapshot.is_degraded());
        assert_eq!(texts(&health), ["cache: dependency is Down"]);

        set(&dependency, DependencyState::Up, true);
        assert!(!health.snapshot().is_degraded());
        assert!(texts(&health).is_empty());
    }

    #[test]
    fn recovery_keeps_other_problems() {
        let health = Health::new();
        health.set(Phase::Serving);
        let cache = fake("cache", DependencyState::Down, true);
        let pg = fake("pg", DependencyState::Pending, true);
        health.track(&cache.dependency, DependencyRole::Informational);
        health.track(&pg.dependency, DependencyRole::Critical);

        assert_eq!(health.snapshot().phase(), Phase::Starting);
        set(&pg, DependencyState::Up, true);
        assert_eq!(health.snapshot().phase(), Phase::Serving);
        assert!(health.snapshot().is_degraded());
        set(&cache, DependencyState::Up, true);
        assert!(!health.snapshot().is_degraded());
    }

    #[test]
    fn worst_phase_wins() {
        let health = Health::new();
        health.set(Phase::Failed);
        let dependency = fake("pg", DependencyState::Down, true);
        health.track(&dependency.dependency, DependencyRole::Critical);
        assert_eq!(health.snapshot().phase(), Phase::Failed);

        health.set(Phase::Unknown);
        assert_eq!(health.snapshot().phase(), Phase::NotServing);

        set(&dependency, DependencyState::Pending, true);
        assert_eq!(health.snapshot().phase(), Phase::Starting);
    }

    #[test]
    fn problem_is_replaced_by_source_and_cleared() {
        let health = Health::new();
        health.set(Phase::Serving);
        health.problem("cache", "cache is unavailable");
        let snapshot = health.snapshot();
        assert_eq!(snapshot.phase(), Phase::Serving);
        assert!(snapshot.is_degraded());
        assert_eq!(texts(&health), ["cache: cache is unavailable"]);

        health.problem("cache", "cache is slow");
        assert_eq!(texts(&health), ["cache: cache is slow"]);

        health.clear_problem("cache");
        assert!(!health.snapshot().is_degraded());

        health.clear_problem("cache");
        assert!(texts(&health).is_empty());
    }

    #[test]
    fn tracking_twice_changes_role() {
        let health = Health::new();
        health.set(Phase::Serving);
        let dependency = fake("pg", DependencyState::Down, true);
        health.track(&dependency.dependency, DependencyRole::Critical);
        assert_eq!(health.snapshot().phase(), Phase::NotServing);

        health.track(&dependency.dependency, DependencyRole::Informational);
        let snapshot = health.snapshot();
        assert_eq!(snapshot.phase(), Phase::Serving);
        assert_eq!(texts(&health), ["pg: dependency is Down"]);
    }

    #[tokio::test]
    async fn change_reaches_subscribers() {
        let health = Health::new();
        let mut changes = health.subscribe();
        health.set(Phase::Serving);
        changes.changed().await.expect("the change is delivered");
        assert_eq!(changes.borrow().phase(), Phase::Serving);
    }

    #[tokio::test]
    async fn dependency_change_reaches_subscribers() {
        let health = Health::new();
        health.set(Phase::Serving);
        let dependency = fake("pg", DependencyState::Up, true);
        health.track(&dependency.dependency, DependencyRole::Critical);
        let mut changes = health.subscribe();
        assert_eq!(changes.borrow().phase(), Phase::Serving);

        set(&dependency, DependencyState::Down, true);
        changes.changed().await.expect("the change is delivered");
        assert_eq!(changes.borrow().phase(), Phase::NotServing);
    }
}
