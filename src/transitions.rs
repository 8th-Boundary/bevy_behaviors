//! Reusable, per-behavior transition queues for ordinary Bevy systems.

use std::any::TypeId;
use std::marker::PhantomData;
use std::ops::DerefMut;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use bevy_app::App;
use bevy_ecs::entity::EntityHashMap;
use bevy_ecs::prelude::{Commands, Entity, Local, Query, Res, ResMut, Resource};
use bevy_ecs::schedule::{IntoScheduleConfigs, SystemSet};
use bevy_ecs::system::SystemParam;
use bevy_utils::Parallel;
use smallvec::SmallVec;

use crate::plan::report_marked_plan_error;
use crate::{
    ActiveBehaviors, Behavior, BehaviorState, BehaviorTransition, BehaviorTransitionToken,
    BehaviorsSet, PhaseStatus, Plan, PlanWorkQueue,
};

#[derive(Clone, Copy)]
struct PendingTransition {
    entity: Entity,
    from: BehaviorState,
    to: BehaviorState,
    token: Option<CompactToken>,
}

#[derive(Default)]
struct ReductionScratch {
    groups: TransitionGroups<PendingTransition>,
    results: Parallel<Vec<ReductionResult>>,
    merged: Vec<ReductionResult>,
}

trait GroupedEntity: Copy {
    fn entity(self) -> Entity;
}
impl GroupedEntity for PendingTransition {
    fn entity(self) -> Entity {
        self.entity
    }
}

struct TransitionGroups<T: GroupedEntity> {
    slots: Vec<Option<(Entity, usize)>>,
    sparse: EntityHashMap<usize>,
    groups: Vec<SmallVec<[T; 1]>>,
}

impl<T: GroupedEntity> Default for TransitionGroups<T> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            sparse: EntityHashMap::default(),
            groups: Vec::new(),
        }
    }
}

impl<T: GroupedEntity> TransitionGroups<T> {
    fn clear(&mut self) {
        for group in &self.groups {
            let entity = group[0].entity();
            if let Some(slot) = self.slots.get_mut(entity.index_u32() as usize) {
                if slot.is_some_and(|(stored, _)| stored == entity) {
                    *slot = None;
                }
            }
        }
        self.groups.clear();
        self.sparse.clear();
    }

    fn get(&self, entity: Entity) -> Option<&SmallVec<[T; 1]>> {
        let index = self
            .slots
            .get(entity.index_u32() as usize)
            .and_then(|slot| *slot)
            .filter(|(stored, _)| *stored == entity)
            .map(|(_, index)| index)
            .or_else(|| self.sparse.get(&entity).copied())?;
        self.groups.get(index)
    }

    fn push(&mut self, pending: T) {
        let entity = pending.entity();
        let index = entity.index_u32() as usize;
        let dense =
            index < self.slots.len().saturating_mul(2).saturating_add(1024) && index < 16_000_000;
        if dense && index >= self.slots.len() {
            self.slots.resize(index + 1, None);
        }
        let existing = if dense {
            self.slots[index]
                .filter(|(stored, _)| *stored == entity)
                .map(|(_, index)| index)
        } else {
            None
        }
        .or_else(|| self.sparse.get(&entity).copied());
        if let Some(index) = existing {
            self.groups[index].push(pending);
            return;
        }
        let group = self.groups.len();
        if dense && self.slots[index].is_none() {
            self.slots[index] = Some((entity, group));
        } else {
            self.sparse.insert(entity, group);
        }
        self.groups.push(SmallVec::from_buf([pending]));
    }
}

struct ReductionResult {
    entity: Entity,
    ready: bool,
    terminal: bool,
    error: Option<(Option<crate::PlanRunId>, u32, crate::BehaviorError)>,
}

#[derive(Clone, Copy)]
struct CompactToken {
    run_id: crate::PlanRunId,
    phase_index: u32,
    slot: u16,
}

/// Opt into collecting transitions of all registered types before reducing
/// them together by entity. Parallel reduction uses `BehaviorParallelism`.
/// Per-entity order within one behavior type is preserved; ordering between
/// different types is unspecified, as with the individual reducers.
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct UnifiedBehaviorTransitions(pub bool);

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum UnifiedSet {
    Collect,
    Reduce,
    Cleanup,
}

#[derive(Clone, Copy)]
struct UnifiedPending {
    kind: TypeId,
    pending: PendingTransition,
    track: bool,
}
impl GroupedEntity for UnifiedPending {
    fn entity(self) -> Entity {
        self.pending.entity
    }
}

#[derive(Resource, Default)]
struct UnifiedQueue(Vec<UnifiedPending>);

#[derive(Resource, Default)]
struct UnifiedRegistry(std::collections::HashMap<TypeId, Arc<UnifiedSink>>);

#[derive(Default)]
struct UnifiedSink {
    enabled: AtomicBool,
    entities: Mutex<Vec<Entity>>,
}

#[derive(Resource)]
struct UnifiedCleanup<T: Behavior> {
    sink: Arc<UnifiedSink>,
    marker: PhantomData<fn() -> T>,
}

#[derive(Default)]
struct UnifiedScratch {
    groups: TransitionGroups<UnifiedPending>,
    workers: Parallel<Vec<UnifiedResult>>,
    merged: Vec<UnifiedResult>,
}

struct UnifiedResult {
    entity: Entity,
    ready: bool,
    terminals: SmallVec<[TypeId; 2]>,
    errors: Vec<(Option<crate::PlanRunId>, u32, crate::BehaviorError)>,
}

pub(crate) fn install_unified(app: &mut App) {
    let schedules = crate::plugin::behavior_schedules(app);
    app.init_resource::<UnifiedBehaviorTransitions>()
        .init_resource::<UnifiedQueue>()
        .init_resource::<UnifiedRegistry>()
        .configure_sets(
            schedules.completion,
            (UnifiedSet::Collect, UnifiedSet::Reduce, UnifiedSet::Cleanup)
                .chain()
                .after(BehaviorsSet::Finalize)
                .before(BehaviorsSet::Control),
        )
        .add_systems(
            schedules.completion,
            reduce_unified
                .in_set(UnifiedSet::Reduce)
                .run_if(unified_enabled),
        );
}

fn unified_enabled(mode: Res<UnifiedBehaviorTransitions>) -> bool {
    mode.0
}
fn unified_disabled(mode: Res<UnifiedBehaviorTransitions>) -> bool {
    !mode.0
}

#[derive(Resource)]
struct TransitionQueue<T: Behavior> {
    pending: Vec<PendingTransition>,
    parallel: Parallel<Vec<PendingTransition>>,
    parallel_count: AtomicUsize,
    marker: PhantomData<fn() -> T>,
}

impl<T: Behavior> Default for TransitionQueue<T> {
    fn default() -> Self {
        Self {
            pending: Vec::new(),
            parallel: Parallel::default(),
            parallel_count: AtomicUsize::new(0),
            marker: PhantomData,
        }
    }
}

/// Shared, worker-local transition producer for parallel behavior queries.
///
/// Producers for the same type can run concurrently. Submit transitions for
/// any one entity in order from a single worker; ordering across workers is
/// unspecified. Records are merged before plan control.
#[derive(SystemParam)]
pub struct ParallelBehaviorTransitionWriter<'w, T: Behavior> {
    queue: Res<'w, TransitionQueue<T>>,
}

/// Worker-local transition sink returned by [`ParallelBehaviorTransitionWriter::local`].
pub trait ParallelBehaviorTransitionSink {
    /// Report a transition on the current worker.
    fn push(&mut self, entity: Entity, from: BehaviorState, to: BehaviorState);
    /// Report a run- and phase-guarded transition on the current worker.
    fn push_token(
        &mut self,
        entity: Entity,
        token: BehaviorTransitionToken,
        from: BehaviorState,
        to: BehaviorState,
    );
}

struct LocalSink<'a, T: Behavior, G: DerefMut<Target = Vec<PendingTransition>>> {
    pending: G,
    initial_len: usize,
    count: &'a AtomicUsize,
    marker: PhantomData<fn() -> T>,
}

impl<T: Behavior, G: DerefMut<Target = Vec<PendingTransition>>> ParallelBehaviorTransitionSink
    for LocalSink<'_, T, G>
{
    fn push(&mut self, entity: Entity, from: BehaviorState, to: BehaviorState) {
        self.pending.push(PendingTransition {
            entity,
            from,
            to,
            token: None,
        });
    }
    fn push_token(
        &mut self,
        entity: Entity,
        token: BehaviorTransitionToken,
        from: BehaviorState,
        to: BehaviorState,
    ) {
        if token.type_id == TypeId::of::<T>() {
            self.pending.push(PendingTransition {
                entity,
                from,
                to,
                token: Some(CompactToken {
                    run_id: token.run_id,
                    phase_index: token.phase_index,
                    slot: token.slot,
                }),
            });
        }
    }
}

impl<T: Behavior, G: DerefMut<Target = Vec<PendingTransition>>> Drop for LocalSink<'_, T, G> {
    fn drop(&mut self) {
        self.count
            .fetch_add(self.pending.len() - self.initial_len, Ordering::Relaxed);
    }
}

impl<T: Behavior> ParallelBehaviorTransitionWriter<'_, T> {
    /// Borrow a retained worker-local buffer. Use with `par_iter_mut().for_each_init`.
    pub fn local(&self) -> impl ParallelBehaviorTransitionSink + '_ {
        let pending = self.queue.parallel.borrow_local_mut();
        let initial_len = pending.len();
        LocalSink::<T, _> {
            pending,
            initial_len,
            count: &self.queue.parallel_count,
            marker: PhantomData,
        }
    }
    /// Report a transition from any worker.
    pub fn push(&self, entity: Entity, from: BehaviorState, to: BehaviorState) {
        self.queue.parallel.scope(|pending| {
            pending.push(PendingTransition {
                entity,
                from,
                to,
                token: None,
            })
        });
        self.queue.parallel_count.fetch_add(1, Ordering::Relaxed);
    }

    /// Report a transition guarded by a captured run and phase token.
    pub fn push_token(
        &self,
        entity: Entity,
        token: BehaviorTransitionToken,
        from: BehaviorState,
        to: BehaviorState,
    ) {
        if token.type_id == TypeId::of::<T>() {
            self.queue.parallel.scope(|pending| {
                pending.push(PendingTransition {
                    entity,
                    from,
                    to,
                    token: Some(CompactToken {
                        run_id: token.run_id,
                        phase_index: token.phase_index,
                        slot: token.slot,
                    }),
                })
            });
            self.queue.parallel_count.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// A retained queue for transitions from one behavior type.
///
/// Call [`BehaviorTransitionAppExt::register_behavior_transitions`] once per
/// behavior type. Writers for different types can run concurrently. The queue
/// is drained before plan control and keeps its allocation for the next update.
#[derive(SystemParam)]
pub struct BehaviorTransitionWriter<'w, T: Behavior> {
    queue: ResMut<'w, TransitionQueue<T>>,
}

impl<T: Behavior> BehaviorTransitionWriter<'_, T> {
    /// Report a transition for the currently active slot of this type.
    pub fn push(&mut self, entity: Entity, from: BehaviorState, to: BehaviorState) {
        self.queue.pending.push(PendingTransition {
            entity,
            from,
            to,
            token: None,
        });
    }

    /// Report a delayed transition, ignoring it if the run or phase changed.
    pub fn push_token(
        &mut self,
        entity: Entity,
        token: BehaviorTransitionToken,
        from: BehaviorState,
        to: BehaviorState,
    ) {
        if token.type_id == TypeId::of::<T>() {
            self.queue.pending.push(PendingTransition {
                entity,
                from,
                to,
                token: Some(CompactToken {
                    run_id: token.run_id,
                    phase_index: token.phase_index,
                    slot: token.slot,
                }),
            });
        }
    }
}

/// Installs the reusable transition queue and reducer for a behavior type.
pub trait BehaviorTransitionAppExt {
    /// Register once before systems using [`BehaviorTransitionWriter`] run.
    fn register_behavior_transitions<T: Behavior>(&mut self) -> &mut Self;
}

impl BehaviorTransitionAppExt for App {
    fn register_behavior_transitions<T: Behavior>(&mut self) -> &mut Self {
        let schedules = crate::plugin::behavior_schedules(self);
        if !self.world().contains_resource::<TransitionQueue<T>>() {
            self.init_resource::<UnifiedBehaviorTransitions>()
                .init_resource::<UnifiedQueue>()
                .init_resource::<UnifiedRegistry>();
            let sink = Arc::new(UnifiedSink::default());
            self.world_mut()
                .resource_mut::<UnifiedRegistry>()
                .0
                .insert(TypeId::of::<T>(), sink.clone());
            self.insert_resource(UnifiedCleanup::<T> {
                sink,
                marker: PhantomData,
            })
            .init_resource::<TransitionQueue<T>>()
            .add_systems(
                schedules.completion,
                reduce_transitions::<T>
                    .run_if(has_transitions::<T>)
                    .run_if(unified_disabled)
                    .after(BehaviorsSet::Finalize)
                    .before(BehaviorsSet::Control),
            )
            .add_systems(
                schedules.completion,
                collect_unified::<T>
                    .in_set(UnifiedSet::Collect)
                    .run_if(unified_enabled)
                    .run_if(has_transitions::<T>),
            )
            .add_systems(
                schedules.completion,
                cleanup_unified::<T>
                    .in_set(UnifiedSet::Cleanup)
                    .run_if(unified_enabled),
            );
        }
        self
    }
}

fn collect_unified<T: Behavior>(
    mut source: ResMut<TransitionQueue<T>>,
    mut output: ResMut<UnifiedQueue>,
    cleanup: Res<UnifiedCleanup<T>>,
    active: Option<Res<ActiveBehaviors<T>>>,
) {
    cleanup
        .sink
        .enabled
        .store(active.is_some(), Ordering::Relaxed);
    let source = &mut *source;
    if source.parallel_count.load(Ordering::Relaxed) != 0 {
        source.parallel.drain_into(&mut source.pending);
        source.parallel_count.store(0, Ordering::Relaxed);
    }
    output
        .0
        .extend(source.pending.drain(..).map(|pending| UnifiedPending {
            kind: TypeId::of::<T>(),
            pending,
            track: active.is_some(),
        }));
}

fn cleanup_unified<T: Behavior>(
    cleanup: Res<UnifiedCleanup<T>>,
    mut active: Option<ResMut<ActiveBehaviors<T>>>,
) {
    let mut entities = cleanup
        .sink
        .entities
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if let Some(active) = active.as_deref_mut() {
        for entity in entities.drain(..) {
            active.remove(entity);
        }
    } else {
        entities.clear();
    }
}

fn reduce_unified(
    mut queue: ResMut<UnifiedQueue>,
    mut plans: Query<(Entity, &mut Plan)>,
    mut work: ResMut<PlanWorkQueue>,
    mut commands: Commands,
    registry: Res<UnifiedRegistry>,
    parallelism: Res<crate::BehaviorParallelism>,
    mut scratch: Local<UnifiedScratch>,
) {
    if queue.0.is_empty() {
        return;
    }
    let parallel = parallelism
        .reduction_threshold
        .is_some_and(|n| queue.0.len() >= n)
        && bevy_tasks::ComputeTaskPool::get().thread_num() > 1
        && queue.0.len().saturating_mul(4) >= plans.iter().len();
    if parallel {
        let scratch = &mut *scratch;
        scratch.groups.clear();
        for record in queue.0.drain(..) {
            scratch.groups.push(record);
        }
        let groups = &scratch.groups;
        let workers = &scratch.workers;
        plans.par_iter_mut().for_each_init(
            || workers.borrow_local_mut(),
            |output, (entity, mut plan)| {
                let Some(records) = groups.get(entity) else {
                    return;
                };
                let mut result = UnifiedResult {
                    entity,
                    ready: false,
                    terminals: SmallVec::new(),
                    errors: Vec::new(),
                };
                for record in records {
                    apply_unified(&mut plan, *record, &mut result);
                }
                output.push(result);
            },
        );
        scratch.workers.drain_into(&mut scratch.merged);
        for result in scratch.merged.drain(..) {
            commit_unified(result, &mut work, &mut commands, &registry);
        }
    } else {
        for record in queue.0.drain(..) {
            let entity = record.pending.entity;
            let Ok((_, mut plan)) = plans.get_mut(entity) else {
                continue;
            };
            let mut result = UnifiedResult {
                entity,
                ready: false,
                terminals: SmallVec::new(),
                errors: Vec::new(),
            };
            apply_unified(&mut plan, record, &mut result);
            commit_unified(result, &mut work, &mut commands, &registry);
        }
    }
}

fn apply_unified(plan: &mut Plan, record: UnifiedPending, result: &mut UnifiedResult) {
    let previous_running = plan.progress().running;
    match apply_pending_kind(plan, record.pending, record.kind) {
        Ok(ready) => {
            result.ready |= ready;
            if record.track && plan.progress().running < previous_running {
                result.terminals.push(record.kind);
            }
        }
        Err(error) => {
            result
                .errors
                .push((plan.run_id(), plan.current().index, error));
            plan.mark_failed();
        }
    }
}

fn commit_unified(
    result: UnifiedResult,
    work: &mut PlanWorkQueue,
    commands: &mut Commands,
    registry: &UnifiedRegistry,
) {
    if result.ready {
        work.enqueue(result.entity);
    }
    for kind in result.terminals {
        if let Some(sink) = registry.0.get(&kind) {
            if sink.enabled.load(Ordering::Relaxed) {
                sink.entities
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .push(result.entity);
            }
        }
    }
    for (run_id, phase, error) in result.errors {
        queue_error(commands, result.entity, run_id, phase, error);
    }
}

fn has_transitions<T: Behavior>(transitions: Res<'_, TransitionQueue<T>>) -> bool {
    !transitions.pending.is_empty() || transitions.parallel_count.load(Ordering::Relaxed) != 0
}

#[allow(clippy::too_many_arguments)] // Independent Bevy system parameters.
fn reduce_transitions<T: Behavior>(
    mut transitions: ResMut<'_, TransitionQueue<T>>,
    mut plans: Query<'_, '_, (Entity, &mut Plan)>,
    mut active: Option<ResMut<'_, ActiveBehaviors<T>>>,
    mut work: ResMut<'_, PlanWorkQueue>,
    mut commands: Commands<'_, '_>,
    mut scratch: Local<'_, ReductionScratch>,
    parallelism: Res<'_, crate::BehaviorParallelism>,
) {
    let transitions = &mut *transitions;
    if transitions.parallel_count.load(Ordering::Relaxed) != 0 {
        transitions.parallel.drain_into(&mut transitions.pending);
        transitions.parallel_count.store(0, Ordering::Relaxed);
    }
    if parallelism
        .reduction_threshold
        .is_some_and(|threshold| transitions.pending.len() >= threshold)
        && bevy_tasks::ComputeTaskPool::get().thread_num() > 1
        && transitions.pending.len().saturating_mul(4) >= plans.iter().len()
    {
        let scratch = &mut *scratch;
        scratch.groups.clear();
        for pending in transitions.pending.drain(..) {
            scratch.groups.push(pending);
        }
        let groups = &scratch.groups;
        let results = &scratch.results;
        plans.par_iter_mut().for_each_init(
            || results.borrow_local_mut(),
            |output, (entity, mut plan)| {
                let Some(pending_group) = groups.get(entity) else {
                    return;
                };
                let mut result = ReductionResult {
                    entity,
                    ready: false,
                    terminal: false,
                    error: None,
                };
                for pending in pending_group {
                    let previous_running = plan.progress().running;
                    match apply_pending::<T>(&mut plan, *pending) {
                        Ok(ready) => {
                            result.ready |= ready;
                            result.terminal |= plan.progress().running < previous_running;
                        }
                        Err(error) => {
                            result.error = Some((plan.run_id(), plan.current().index, error));
                            plan.mark_failed();
                        }
                    }
                }
                output.push(result);
            },
        );
        scratch.results.drain_into(&mut scratch.merged);
        for result in scratch.merged.drain(..) {
            if result.ready {
                work.enqueue(result.entity);
            }
            if result.terminal {
                if let Some(active) = active.as_deref_mut() {
                    active.remove(result.entity);
                }
            }
            if let Some((run_id, phase, error)) = result.error {
                queue_error(&mut commands, result.entity, run_id, phase, error);
            }
        }
        return;
    }
    for pending in transitions.pending.drain(..) {
        let entity = pending.entity;
        let Ok((_, mut plan)) = plans.get_mut(entity) else {
            continue;
        };
        let previous_running = plan.progress().running;
        let result = apply_pending::<T>(&mut plan, pending);
        if result.is_ok() && plan.progress().running < previous_running {
            if let Some(active) = active.as_deref_mut() {
                active.remove(entity);
            }
        }
        match result {
            Ok(true) => {
                work.enqueue(entity);
            }
            Ok(false) => {}
            Err(error) => {
                let run_id = plan.run_id();
                let phase = plan.current().index;
                plan.mark_failed();
                queue_error(&mut commands, entity, run_id, phase, error);
            }
        }
    }
}

#[inline]
fn apply_pending<T: Behavior>(
    plan: &mut Plan,
    pending: PendingTransition,
) -> Result<bool, crate::BehaviorError> {
    apply_pending_kind(plan, pending, TypeId::of::<T>())
}

#[inline]
fn apply_pending_kind(
    plan: &mut Plan,
    pending: PendingTransition,
    kind: TypeId,
) -> Result<bool, crate::BehaviorError> {
    let transition = BehaviorTransition::new(pending.entity, kind, pending.from, pending.to);
    match pending.token {
        Some(token) => plan.apply_token_transition(
            transition,
            BehaviorTransitionToken {
                run_id: token.run_id,
                phase_index: token.phase_index,
                slot: token.slot,
                type_id: kind,
            },
        ),
        None => plan.apply_transition(transition),
    }
}

fn queue_error(
    commands: &mut Commands<'_, '_>,
    entity: Entity,
    run_id: Option<crate::PlanRunId>,
    phase: u32,
    error: crate::BehaviorError,
) {
    commands.queue(move |world: &mut bevy_ecs::world::World| {
        if world.get::<Plan>(entity).is_some_and(|plan| {
            plan.run_id() == run_id
                && plan.current().index == phase
                && plan.current().status == PhaseStatus::Error
        }) {
            report_marked_plan_error(world, entity, error);
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn transition_queue_records_remain_compact() {
        println!(
            "Plan: {} bytes; pending transition: {} bytes",
            std::mem::size_of::<crate::Plan>(),
            std::mem::size_of::<super::PendingTransition>()
        );
        assert!(std::mem::size_of::<super::PendingTransition>() <= 32);
    }
}
