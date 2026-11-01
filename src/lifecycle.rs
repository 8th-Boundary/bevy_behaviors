//! Optional typed lifecycle processing for single-behavior phases.

use std::any::TypeId;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::{Arc, Mutex};

use bevy_app::App;
use bevy_ecs::entity::EntityHashMap;
use bevy_ecs::prelude::{Commands, Entity, Local, Query, Res, ResMut, Resource, World};
use bevy_ecs::schedule::IntoScheduleConfigs;
use bevy_utils::Parallel;

use crate::behavior::RuntimeBehavior;
use crate::plan::{report_activation_error, ApplyPhaseEnter, PlanDefinition};
use crate::plugin::LifecycleSet;
use crate::{ActiveBehaviors, Behavior, BehaviorError, BehaviorState, Plan, PlanRunId};

#[derive(Clone)]
pub(crate) struct EnterRequest {
    pub entity: Entity,
    pub run_id: PlanRunId,
    pub phase: usize,
    pub data: Arc<[u8]>,
    pub start: usize,
    pub end: usize,
}

enum EnterResult<T> {
    Active(Entity),
    Missing(EnterRequest, T),
    Error(EnterRequest, BehaviorError),
}

struct EnterScratch<T: Behavior> {
    pending: Vec<EnterRequest>,
    indices: EntityHashMap<usize>,
    results: Parallel<Vec<EnterResult<T>>>,
    merged: Vec<EnterResult<T>>,
}

impl<T: Behavior> Default for EnterScratch<T> {
    fn default() -> Self {
        Self {
            pending: Vec::new(),
            indices: EntityHashMap::default(),
            results: Parallel::default(),
            merged: Vec::new(),
        }
    }
}

pub(crate) struct ExitRequest {
    pub entity: Entity,
    pub run_id: PlanRunId,
}

#[derive(Clone)]
pub(crate) struct PairRequest {
    pub entity: Entity,
    pub run_id: PlanRunId,
    pub phase: usize,
    pub definition: Arc<PlanDefinition>,
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub(crate) struct PairKey(TypeId, TypeId);

impl PairKey {
    pub(crate) fn new(a: TypeId, b: TypeId) -> Self {
        if a < b {
            Self(a, b)
        } else {
            Self(b, a)
        }
    }
}

#[derive(Default)]
struct PairQueue {
    enters: Vec<PairRequest>,
    exits: Vec<PairRequest>,
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub(crate) struct TripleKey([TypeId; 3]);

impl TripleKey {
    pub(crate) fn new(a: TypeId, b: TypeId, c: TypeId) -> Self {
        let mut types = [a, b, c];
        types.sort_unstable();
        Self(types)
    }
}

#[derive(Default)]
struct TypedQueue {
    pending: Vec<EnterRequest>,
    exits: Vec<ExitRequest>,
    error: Option<BehaviorError>,
    parallel_allowed: bool,
}

#[derive(Default, Resource)]
pub(crate) struct LifecycleRegistry {
    indices: HashMap<TypeId, usize>,
    queues: Vec<Arc<Mutex<TypedQueue>>>,
    pairs: HashMap<PairKey, Arc<Mutex<PairQueue>>>,
    triples: HashMap<TripleKey, Arc<Mutex<PairQueue>>>,
}

impl LifecycleRegistry {
    pub(crate) fn has_single(&self) -> bool {
        !self.queues.is_empty()
    }

    pub(crate) fn has_pairs(&self) -> bool {
        !self.pairs.is_empty()
    }

    pub(crate) fn has_triples(&self) -> bool {
        !self.triples.is_empty()
    }

    pub(crate) fn contains_triple(&self, a: TypeId, b: TypeId, c: TypeId) -> bool {
        self.triples.contains_key(&TripleKey::new(a, b, c))
    }

    pub(crate) fn contains(&self, kind: TypeId) -> bool {
        self.indices.contains_key(&kind)
    }

    pub(crate) fn index(&self, kind: TypeId) -> Option<usize> {
        self.indices.get(&kind).copied()
    }

    pub(crate) fn contains_pair(&self, a: TypeId, b: TypeId) -> bool {
        self.pairs.contains_key(&PairKey::new(a, b))
    }

    pub(crate) fn flush(&self, batches: &mut LifecycleBatches) {
        let parallel_allowed = batches
            .0
            .iter()
            .filter(|batch| !batch.enters.is_empty())
            .take(2)
            .count()
            == 1;
        for (index, batch) in batches.0.iter_mut().enumerate() {
            if !batch.enters.is_empty() || !batch.exits.is_empty() {
                if let Some(queue) = self.queues.get(index) {
                    let mut queue = queue.lock().unwrap_or_else(|error| error.into_inner());
                    queue.parallel_allowed = parallel_allowed;
                    if queue.pending.is_empty() {
                        std::mem::swap(&mut queue.pending, &mut batch.enters);
                    } else {
                        queue.pending.append(&mut batch.enters);
                    }
                    if queue.exits.is_empty() {
                        std::mem::swap(&mut queue.exits, &mut batch.exits);
                    } else {
                        queue.exits.append(&mut batch.exits);
                    }
                }
            }
        }
        for (kind, batch) in &mut batches.1 {
            if !batch.enters.is_empty() || !batch.exits.is_empty() {
                if let Some(queue) = self.pairs.get(kind) {
                    let mut queue = queue.lock().unwrap_or_else(|error| error.into_inner());
                    if queue.enters.is_empty() {
                        std::mem::swap(&mut queue.enters, &mut batch.enters);
                    } else {
                        queue.enters.append(&mut batch.enters);
                    }
                    if queue.exits.is_empty() {
                        std::mem::swap(&mut queue.exits, &mut batch.exits);
                    } else {
                        queue.exits.append(&mut batch.exits);
                    }
                }
            }
        }
        for (kind, batch) in &mut batches.2 {
            if !batch.enters.is_empty() || !batch.exits.is_empty() {
                if let Some(queue) = self.triples.get(kind) {
                    let mut queue = queue.lock().unwrap_or_else(|error| error.into_inner());
                    if queue.enters.is_empty() {
                        std::mem::swap(&mut queue.enters, &mut batch.enters);
                    } else {
                        queue.enters.append(&mut batch.enters);
                    }
                    if queue.exits.is_empty() {
                        std::mem::swap(&mut queue.exits, &mut batch.exits);
                    } else {
                        queue.exits.append(&mut batch.exits);
                    }
                }
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct LifecycleBatches(
    Vec<LifecycleBatch>,
    HashMap<PairKey, PairQueue>,
    HashMap<TripleKey, PairQueue>,
);

#[derive(Default)]
struct LifecycleBatch {
    enters: Vec<EnterRequest>,
    exits: Vec<ExitRequest>,
}

impl LifecycleBatches {
    fn batch(&mut self, index: usize) -> &mut LifecycleBatch {
        if self.0.len() <= index {
            self.0.resize_with(index + 1, LifecycleBatch::default);
        }
        &mut self.0[index]
    }

    pub(crate) fn push(&mut self, index: usize, request: EnterRequest) {
        self.batch(index).enters.push(request);
    }

    pub(crate) fn push_exit(&mut self, index: usize, request: ExitRequest) {
        self.batch(index).exits.push(request);
    }

    pub(crate) fn push_pair(&mut self, a: TypeId, b: TypeId, request: PairRequest, exit: bool) {
        let queue = self.1.entry(PairKey::new(a, b)).or_default();
        if exit {
            queue.exits.push(request);
        } else {
            queue.enters.push(request);
        }
    }

    pub(crate) fn push_triple(
        &mut self,
        a: TypeId,
        b: TypeId,
        c: TypeId,
        request: PairRequest,
        exit: bool,
    ) {
        let queue = self.2.entry(TripleKey::new(a, b, c)).or_default();
        if exit {
            queue.exits.push(request);
        } else {
            queue.enters.push(request);
        }
    }
}

#[derive(Resource)]
struct TypedEnters<T: Behavior> {
    queue: Arc<Mutex<TypedQueue>>,
    marker: PhantomData<fn() -> T>,
}

#[derive(Resource)]
struct TypedPairs<A: Behavior, B: Behavior> {
    queue: Arc<Mutex<PairQueue>>,
    marker: PhantomData<fn() -> (A, B)>,
}

#[derive(Resource)]
struct TypedTriples<A: Behavior, B: Behavior, C: Behavior> {
    queue: Arc<Mutex<PairQueue>>,
    marker: PhantomData<fn(A, B, C)>,
}

/// Installs typed activation systems for state-based behaviors.
///
/// Single-behavior phases are dispatched from the normal plan system in
/// batches. Existing components are reset through typed queries. Missing
/// components use deferred insertion. Registered pairs can also use a typed
/// path; other phases retain the ordered lifecycle path and rollback behavior.
pub trait BehaviorLifecycleAppExt {
    /// Register a behavior type before its plans are activated.
    #[cfg(feature = "semantics")]
    fn register_behavior_lifecycle<T: Behavior + bevy_semantics::SemanticComponent>(
        &mut self,
    ) -> &mut Self;

    /// Register a behavior type before its plans are activated.
    #[cfg(not(feature = "semantics"))]
    fn register_behavior_lifecycle<T: Behavior>(&mut self) -> &mut Self;

    /// Batch ordered two-behavior state-based phases when both components are resident.
    #[cfg(feature = "semantics")]
    fn register_behavior_pair<
        A: Behavior + bevy_semantics::SemanticComponent,
        B: Behavior + bevy_semantics::SemanticComponent,
    >(
        &mut self,
    ) -> &mut Self;
    /// Batch ordered two-behavior state-based phases when both components are resident.
    #[cfg(not(feature = "semantics"))]
    fn register_behavior_pair<A: Behavior, B: Behavior>(&mut self) -> &mut Self;

    /// Batch ordered three-behavior state-based phases with resident components.
    #[cfg(feature = "semantics")]
    fn register_behavior_triple<
        A: Behavior + bevy_semantics::SemanticComponent,
        B: Behavior + bevy_semantics::SemanticComponent,
        C: Behavior + bevy_semantics::SemanticComponent,
    >(
        &mut self,
    ) -> &mut Self;
    /// Batch ordered three-behavior state-based phases with resident components.
    #[cfg(not(feature = "semantics"))]
    fn register_behavior_triple<A: Behavior, B: Behavior, C: Behavior>(&mut self) -> &mut Self;
}

impl BehaviorLifecycleAppExt for App {
    #[cfg(feature = "semantics")]
    fn register_behavior_lifecycle<T: Behavior + bevy_semantics::SemanticComponent>(
        &mut self,
    ) -> &mut Self {
        install::<T>(self)
    }

    #[cfg(not(feature = "semantics"))]
    fn register_behavior_lifecycle<T: Behavior>(&mut self) -> &mut Self {
        install::<T>(self)
    }

    #[cfg(feature = "semantics")]
    fn register_behavior_pair<
        A: Behavior + bevy_semantics::SemanticComponent,
        B: Behavior + bevy_semantics::SemanticComponent,
    >(
        &mut self,
    ) -> &mut Self {
        install_pair::<A, B>(self)
    }
    #[cfg(not(feature = "semantics"))]
    fn register_behavior_pair<A: Behavior, B: Behavior>(&mut self) -> &mut Self {
        install_pair::<A, B>(self)
    }

    #[cfg(feature = "semantics")]
    fn register_behavior_triple<
        A: Behavior + bevy_semantics::SemanticComponent,
        B: Behavior + bevy_semantics::SemanticComponent,
        C: Behavior + bevy_semantics::SemanticComponent,
    >(
        &mut self,
    ) -> &mut Self {
        install_triple::<A, B, C>(self)
    }
    #[cfg(not(feature = "semantics"))]
    fn register_behavior_triple<A: Behavior, B: Behavior, C: Behavior>(&mut self) -> &mut Self {
        install_triple::<A, B, C>(self)
    }
}

fn install_pair<A: RuntimeBehavior, B: RuntimeBehavior>(app: &mut App) -> &mut App {
    let schedules = crate::plugin::behavior_schedules(app);
    assert_ne!(
        TypeId::of::<A>(),
        TypeId::of::<B>(),
        "a behavior pair requires distinct types"
    );
    assert!(
        A::POLICY == crate::BehaviorPolicy::StateBased
            && B::POLICY == crate::BehaviorPolicy::StateBased,
        "typed behavior pairs require state-based behaviors"
    );
    app.init_resource::<LifecycleRegistry>();
    let key = PairKey::new(TypeId::of::<A>(), TypeId::of::<B>());
    if app
        .world()
        .resource::<LifecycleRegistry>()
        .pairs
        .contains_key(&key)
    {
        return app;
    }
    let queue = Arc::new(Mutex::new(PairQueue::default()));
    app.world_mut()
        .resource_mut::<LifecycleRegistry>()
        .pairs
        .insert(key, queue.clone());
    app.insert_resource(TypedPairs::<A, B> {
        queue,
        marker: PhantomData,
    })
    .add_systems(
        schedules.activation,
        process_pair_exits::<A, B>.in_set(LifecycleSet::Exit),
    )
    .add_systems(
        schedules.completion,
        process_pair_exits::<A, B>.in_set(LifecycleSet::Exit),
    )
    .add_systems(
        schedules.activation,
        process_pair_enters::<A, B>.in_set(LifecycleSet::Enter),
    )
    .add_systems(
        schedules.completion,
        process_pair_enters::<A, B>.in_set(LifecycleSet::Enter),
    );
    app
}

fn install_triple<A: RuntimeBehavior, B: RuntimeBehavior, C: RuntimeBehavior>(
    app: &mut App,
) -> &mut App {
    let schedules = crate::plugin::behavior_schedules(app);
    let ids = [TypeId::of::<A>(), TypeId::of::<B>(), TypeId::of::<C>()];
    assert!(
        ids[0] != ids[1] && ids[0] != ids[2] && ids[1] != ids[2],
        "a behavior triple requires distinct types"
    );
    assert!(
        [A::POLICY, B::POLICY, C::POLICY]
            .iter()
            .all(|policy| *policy == crate::BehaviorPolicy::StateBased),
        "typed behavior triples require state-based behaviors"
    );
    app.init_resource::<LifecycleRegistry>();
    let key = TripleKey::new(ids[0], ids[1], ids[2]);
    if app
        .world()
        .resource::<LifecycleRegistry>()
        .triples
        .contains_key(&key)
    {
        return app;
    }
    let queue = Arc::new(Mutex::new(PairQueue::default()));
    app.world_mut()
        .resource_mut::<LifecycleRegistry>()
        .triples
        .insert(key, queue.clone());
    app.insert_resource(TypedTriples::<A, B, C> {
        queue,
        marker: PhantomData,
    })
    .add_systems(
        schedules.activation,
        process_triple_exits::<A, B, C>.in_set(LifecycleSet::Exit),
    )
    .add_systems(
        schedules.completion,
        process_triple_exits::<A, B, C>.in_set(LifecycleSet::Exit),
    )
    .add_systems(
        schedules.activation,
        process_triple_enters::<A, B, C>.in_set(LifecycleSet::Enter),
    )
    .add_systems(
        schedules.completion,
        process_triple_enters::<A, B, C>.in_set(LifecycleSet::Enter),
    );
    app
}

#[allow(clippy::type_complexity)]
fn process_triple_exits<A: RuntimeBehavior, B: RuntimeBehavior, C: RuntimeBehavior>(
    typed: Res<TypedTriples<A, B, C>>,
    mut components: Query<(&Plan, Option<&mut A>, Option<&mut B>, Option<&mut C>)>,
    mut active_a: Option<ResMut<ActiveBehaviors<A>>>,
    mut active_b: Option<ResMut<ActiveBehaviors<B>>>,
    mut active_c: Option<ResMut<ActiveBehaviors<C>>>,
) {
    let mut queue = typed
        .queue
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for request in queue.exits.drain(..) {
        let Ok((plan, mut a, mut b, mut c)) = components.get_mut(request.entity) else {
            continue;
        };
        if plan.run_id() != Some(request.run_id) {
            continue;
        }
        let phase = request.definition.phases[request.phase];
        for entry in &request.definition.behaviors[phase.start as usize..phase.end as usize] {
            if entry.type_id == TypeId::of::<A>() {
                if let Some(value) = a.as_deref_mut() {
                    value.set_state(BehaviorState::Inactive);
                }
            } else if entry.type_id == TypeId::of::<B>() {
                if let Some(value) = b.as_deref_mut() {
                    value.set_state(BehaviorState::Inactive);
                }
            } else if entry.type_id == TypeId::of::<C>() {
                if let Some(value) = c.as_deref_mut() {
                    value.set_state(BehaviorState::Inactive);
                }
            }
        }
        if let Some(active) = active_a.as_deref_mut() {
            active.remove(request.entity);
        }
        if let Some(active) = active_b.as_deref_mut() {
            active.remove(request.entity);
        }
        if let Some(active) = active_c.as_deref_mut() {
            active.remove(request.entity);
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn process_triple_enters<A: RuntimeBehavior, B: RuntimeBehavior, C: RuntimeBehavior>(
    typed: Res<TypedTriples<A, B, C>>,
    mut components: Query<(&Plan, Option<&mut A>, Option<&mut B>, Option<&mut C>)>,
    mut active_a: Option<ResMut<ActiveBehaviors<A>>>,
    mut active_b: Option<ResMut<ActiveBehaviors<B>>>,
    mut active_c: Option<ResMut<ActiveBehaviors<C>>>,
    mut commands: Commands,
    #[cfg(feature = "semantics")] mut reader: bevy_semantics::SemanticReader,
    #[cfg(feature = "semantics")] semantics: Res<bevy_semantics::Semantics>,
    #[cfg(feature = "semantics")] mappings: Res<bevy_semantics::SemanticComponents>,
    #[cfg(feature = "semantics")] id_a: bevy_ecs::component::ComponentIdFor<A>,
    #[cfg(feature = "semantics")] id_b: bevy_ecs::component::ComponentIdFor<B>,
    #[cfg(feature = "semantics")] id_c: bevy_ecs::component::ComponentIdFor<C>,
) {
    let mut queue = typed
        .queue
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if queue.enters.is_empty() {
        return;
    }
    #[cfg(feature = "semantics")]
    let ready = {
        let snapshot = reader.snapshot();
        semantic_ready::<A>(&semantics, &mappings, snapshot, *id_a)
            && semantic_ready::<B>(&semantics, &mappings, snapshot, *id_b)
            && semantic_ready::<C>(&semantics, &mappings, snapshot, *id_c)
    };
    #[cfg(not(feature = "semantics"))]
    let ready = true;
    for request in queue.enters.drain(..) {
        let Ok((plan, a, b, c)) = components.get_mut(request.entity) else {
            continue;
        };
        if !pair_valid(plan, &request) {
            continue;
        }
        let (Some(mut a), Some(mut b), Some(mut c)) = (a, b, c) else {
            queue_ordered_pair(&mut commands, request);
            continue;
        };
        if !ready {
            queue_ordered_pair(&mut commands, request);
            continue;
        }
        let phase = request.definition.phases[request.phase];
        let entries = &request.definition.behaviors[phase.start as usize..phase.end as usize];
        // Validate all ranges before touching components, preserving fallback semantics.
        if entries.iter().any(|entry| {
            entry
                .offset
                .checked_add(entry.len)
                .and_then(|end| {
                    request
                        .definition
                        .data
                        .get(entry.offset as usize..end as usize)
                })
                .is_none()
        }) {
            queue_ordered_pair(&mut commands, request);
            continue;
        }
        for (index, entry) in entries.iter().enumerate() {
            let bytes = &request.definition.data
                [entry.offset as usize..(entry.offset + entry.len) as usize];
            let result = if entry.type_id == TypeId::of::<A>() {
                enter_resident(request.entity, &mut *a, bytes, active_a.as_deref_mut())
            } else if entry.type_id == TypeId::of::<B>() {
                enter_resident(request.entity, &mut *b, bytes, active_b.as_deref_mut())
            } else {
                enter_resident(request.entity, &mut *c, bytes, active_c.as_deref_mut())
            };
            if let Err(error) = result {
                for previous in entries[..index].iter().rev() {
                    if previous.type_id == TypeId::of::<A>() {
                        a.set_state(BehaviorState::Inactive);
                        if let Some(active) = active_a.as_deref_mut() {
                            active.remove(request.entity);
                        }
                    } else if previous.type_id == TypeId::of::<B>() {
                        b.set_state(BehaviorState::Inactive);
                        if let Some(active) = active_b.as_deref_mut() {
                            active.remove(request.entity);
                        }
                    } else {
                        c.set_state(BehaviorState::Inactive);
                        if let Some(active) = active_c.as_deref_mut() {
                            active.remove(request.entity);
                        }
                    }
                }
                commands.queue(move |world: &mut World| {
                    if world
                        .get::<Plan>(request.entity)
                        .is_some_and(|plan| pair_valid(plan, &request))
                    {
                        report_activation_error(world, request.entity, error);
                    }
                });
                break;
            }
        }
    }
}

fn pair_valid(plan: &Plan, request: &PairRequest) -> bool {
    plan.run_id() == Some(request.run_id)
        && plan.current().index as usize == request.phase
        && plan.current().status.is_active()
}

fn pair_first<A: Behavior>(request: &PairRequest) -> bool {
    let phase = request.definition.phases[request.phase];
    request.definition.behaviors[phase.start as usize].type_id == TypeId::of::<A>()
}

fn process_pair_exits<A: RuntimeBehavior, B: RuntimeBehavior>(
    typed: Res<'_, TypedPairs<A, B>>,
    mut components: Query<'_, '_, (&Plan, Option<&mut A>, Option<&mut B>)>,
    mut active_a: Option<ResMut<'_, ActiveBehaviors<A>>>,
    mut active_b: Option<ResMut<'_, ActiveBehaviors<B>>>,
) {
    let mut queue = typed
        .queue
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for request in queue.exits.drain(..) {
        let Ok((plan, mut a, mut b)) = components.get_mut(request.entity) else {
            continue;
        };
        if plan.run_id() != Some(request.run_id) {
            continue;
        }
        if pair_first::<A>(&request) {
            if let Some(a) = a.as_deref_mut() {
                a.set_state(BehaviorState::Inactive);
            }
            if let Some(b) = b.as_deref_mut() {
                b.set_state(BehaviorState::Inactive);
            }
        } else {
            if let Some(b) = b.as_deref_mut() {
                b.set_state(BehaviorState::Inactive);
            }
            if let Some(a) = a.as_deref_mut() {
                a.set_state(BehaviorState::Inactive);
            }
        }
        if let Some(active) = active_a.as_deref_mut() {
            active.remove(request.entity);
        }
        if let Some(active) = active_b.as_deref_mut() {
            active.remove(request.entity);
        }
    }
}

#[cfg(feature = "semantics")]
fn semantic_ready<T: RuntimeBehavior>(
    semantics: &bevy_semantics::Semantics,
    mappings: &bevy_semantics::SemanticComponents,
    snapshot: &bevy_semantics::SemanticSnapshot,
    id: bevy_ecs::component::ComponentId,
) -> bool {
    use bevy_semantics::core::IS_A;
    mappings.component_id(T::KIND) == Some(id)
        && mappings.kind(id) == Some(T::KIND)
        && semantics.kind_of::<T>() == Ok(T::KIND)
        && snapshot.kind(T::KIND_NAME) == Some(T::KIND)
        && snapshot.has_edge(T::KIND, IS_A, crate::BEHAVIOR)
        && snapshot.has_edge(T::KIND, crate::USES_POLICY, crate::policy_kind(T::POLICY))
}

#[allow(clippy::too_many_arguments)] // Independent Bevy system parameters.
fn process_pair_enters<A: RuntimeBehavior, B: RuntimeBehavior>(
    typed: Res<'_, TypedPairs<A, B>>,
    mut components: Query<'_, '_, (&Plan, Option<&mut A>, Option<&mut B>)>,
    mut active_a: Option<ResMut<'_, ActiveBehaviors<A>>>,
    mut active_b: Option<ResMut<'_, ActiveBehaviors<B>>>,
    mut commands: Commands<'_, '_>,
    #[cfg(feature = "semantics")] mut reader: bevy_semantics::SemanticReader<'_, '_>,
    #[cfg(feature = "semantics")] semantics: Res<'_, bevy_semantics::Semantics>,
    #[cfg(feature = "semantics")] mappings: Res<'_, bevy_semantics::SemanticComponents>,
    #[cfg(feature = "semantics")] id_a: bevy_ecs::component::ComponentIdFor<'_, A>,
    #[cfg(feature = "semantics")] id_b: bevy_ecs::component::ComponentIdFor<'_, B>,
) {
    let mut queue = typed
        .queue
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if queue.enters.is_empty() {
        return;
    }
    #[cfg(feature = "semantics")]
    let ready = {
        let snapshot = reader.snapshot();
        semantic_ready::<A>(&semantics, &mappings, snapshot, *id_a)
            && semantic_ready::<B>(&semantics, &mappings, snapshot, *id_b)
    };
    #[cfg(not(feature = "semantics"))]
    let ready = true;
    for request in queue.enters.drain(..) {
        let Ok((plan, a, b)) = components.get_mut(request.entity) else {
            continue;
        };
        if !pair_valid(plan, &request) {
            continue;
        }
        let (Some(mut a), Some(mut b)) = (a, b) else {
            queue_ordered_pair(&mut commands, request);
            continue;
        };
        if !ready {
            queue_ordered_pair(&mut commands, request);
            continue;
        }
        let phase = request.definition.phases[request.phase];
        let first = request.definition.behaviors[phase.start as usize];
        let second = request.definition.behaviors[phase.start as usize + 1];
        let Some(first_bytes) = first.offset.checked_add(first.len).and_then(|end| {
            request
                .definition
                .data
                .get(first.offset as usize..end as usize)
        }) else {
            queue_ordered_pair(&mut commands, request);
            continue;
        };
        let Some(second_bytes) = second.offset.checked_add(second.len).and_then(|end| {
            request
                .definition
                .data
                .get(second.offset as usize..end as usize)
        }) else {
            queue_ordered_pair(&mut commands, request);
            continue;
        };
        let a_first = pair_first::<A>(&request);
        let result = if a_first {
            enter_resident(
                request.entity,
                &mut *a,
                first_bytes,
                active_a.as_deref_mut(),
            )
            .and_then(|()| {
                match enter_resident(
                    request.entity,
                    &mut *b,
                    second_bytes,
                    active_b.as_deref_mut(),
                ) {
                    Ok(()) => Ok(()),
                    Err(error) => {
                        a.set_state(BehaviorState::Inactive);
                        if let Some(active) = active_a.as_deref_mut() {
                            active.remove(request.entity);
                        }
                        Err(error)
                    }
                }
            })
        } else {
            enter_resident(
                request.entity,
                &mut *b,
                first_bytes,
                active_b.as_deref_mut(),
            )
            .and_then(|()| {
                match enter_resident(
                    request.entity,
                    &mut *a,
                    second_bytes,
                    active_a.as_deref_mut(),
                ) {
                    Ok(()) => Ok(()),
                    Err(error) => {
                        b.set_state(BehaviorState::Inactive);
                        if let Some(active) = active_b.as_deref_mut() {
                            active.remove(request.entity);
                        }
                        Err(error)
                    }
                }
            })
        };
        if let Err(error) = result {
            commands.queue(move |world: &mut World| {
                if world
                    .get::<Plan>(request.entity)
                    .is_some_and(|plan| pair_valid(plan, &request))
                {
                    report_activation_error(world, request.entity, error);
                }
            });
        }
    }
}

fn enter_resident<T: Behavior>(
    entity: Entity,
    component: &mut T,
    bytes: &[u8],
    active: Option<&mut ActiveBehaviors<T>>,
) -> Result<(), BehaviorError> {
    component.decode_into(bytes)?;
    component.set_state(BehaviorState::Start);
    if let Some(active) = active {
        active.insert(entity);
    }
    Ok(())
}

fn queue_ordered_pair(commands: &mut Commands<'_, '_>, request: PairRequest) {
    commands.queue(ApplyPhaseEnter {
        entity: request.entity,
        definition: request.definition,
        phase_index: request.phase,
        run_id: Some(request.run_id),
    });
}

fn install<T: RuntimeBehavior>(app: &mut App) -> &mut App {
    let schedules = crate::plugin::behavior_schedules(app);
    app.init_resource::<LifecycleRegistry>();
    if !app.world().contains_resource::<TypedEnters<T>>() {
        let queue = Arc::new(Mutex::new(TypedQueue::default()));
        {
            let mut registry = app.world_mut().resource_mut::<LifecycleRegistry>();
            let index = registry.queues.len();
            registry.queues.push(queue.clone());
            registry.indices.insert(TypeId::of::<T>(), index);
        }
        app.insert_resource(TypedEnters::<T> {
            queue,
            marker: PhantomData,
        })
        .add_systems(
            schedules.activation,
            validate::<T>.in_set(LifecycleSet::Validate),
        )
        .add_systems(
            schedules.completion,
            validate::<T>.in_set(LifecycleSet::Validate),
        )
        .add_systems(
            schedules.activation,
            process_exits::<T>.in_set(LifecycleSet::Exit),
        )
        .add_systems(
            schedules.completion,
            process_exits::<T>.in_set(LifecycleSet::Exit),
        )
        .add_systems(
            schedules.activation,
            process_enters::<T>.in_set(LifecycleSet::Enter),
        )
        .add_systems(
            schedules.completion,
            process_enters::<T>.in_set(LifecycleSet::Enter),
        );
    }
    app
}

fn process_exits<T: RuntimeBehavior>(
    typed: Res<'_, TypedEnters<T>>,
    mut components: Query<'_, '_, (&Plan, &mut T)>,
    mut active: Option<ResMut<'_, ActiveBehaviors<T>>>,
) {
    let mut queue = typed
        .queue
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for request in queue.exits.drain(..) {
        if let Ok((plan, mut component)) = components.get_mut(request.entity) {
            if plan.run_id() == Some(request.run_id) {
                component.set_state(BehaviorState::Inactive);
                if let Some(active) = active.as_deref_mut() {
                    active.remove(request.entity);
                }
            }
        }
    }
}

fn validate<T: RuntimeBehavior>(
    typed: Res<'_, TypedEnters<T>>,
    #[cfg(feature = "semantics")] mut reader: bevy_semantics::SemanticReader<'_, '_>,
    #[cfg(feature = "semantics")] semantics: Res<'_, bevy_semantics::Semantics>,
    #[cfg(feature = "semantics")] mappings: Res<'_, bevy_semantics::SemanticComponents>,
    #[cfg(feature = "semantics")] component_id: bevy_ecs::component::ComponentIdFor<'_, T>,
    #[cfg(feature = "semantics")] mut commands: Commands<'_, '_>,
) {
    if typed
        .queue
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .pending
        .is_empty()
    {
        return;
    }
    #[cfg(feature = "semantics")]
    {
        use bevy_semantics::core::IS_A;
        let snapshot = reader.snapshot();
        if mappings.component_id(T::KIND) == Some(*component_id)
            && mappings.kind(*component_id) == Some(T::KIND)
            && semantics.kind_of::<T>() == Ok(T::KIND)
            && snapshot.kind(T::KIND_NAME) == Some(T::KIND)
            && snapshot.has_edge(T::KIND, IS_A, crate::BEHAVIOR)
            && snapshot.has_edge(T::KIND, crate::USES_POLICY, crate::policy_kind(T::POLICY))
        {
            return;
        }
        let queue = Arc::clone(&typed.queue);
        commands.queue(move |world: &mut World| {
            let error = crate::BehaviorSemanticWorldExt::try_register_semantic_behavior::<T>(world)
                .err()
                .map(|source| BehaviorError::SemanticRegistration {
                    type_name: core::any::type_name::<T>(),
                    source,
                });
            queue
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .error = error;
        });
    }
}

fn process_enters<T: RuntimeBehavior>(
    typed: Res<'_, TypedEnters<T>>,
    mut components: Query<'_, '_, (Entity, &Plan, Option<&mut T>)>,
    mut active: Option<ResMut<'_, ActiveBehaviors<T>>>,
    mut commands: Commands<'_, '_>,
    mut scratch: Local<'_, EnterScratch<T>>,
    parallelism: Res<'_, crate::BehaviorParallelism>,
) {
    let mut queue = typed
        .queue
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let error = queue.error.take();
    let parallel_allowed = queue.parallel_allowed;
    std::mem::swap(&mut queue.pending, &mut scratch.pending);
    drop(queue);

    if parallel_allowed
        && parallelism
            .activation_threshold
            .is_some_and(|threshold| scratch.pending.len() >= threshold)
        && error.is_none()
        && bevy_tasks::ComputeTaskPool::get().thread_num() > 1
        && scratch.pending.len().saturating_mul(4) >= components.iter().len()
    {
        let scratch = &mut *scratch;
        scratch.indices.clear();
        let mut unique = true;
        for (index, request) in scratch.pending.iter().enumerate() {
            if scratch.indices.insert(request.entity, index).is_some() {
                unique = false;
                break;
            }
        }
        if unique {
            let indices = &scratch.indices;
            let requests = &scratch.pending;
            let results = &scratch.results;
            let track_active = active.is_some();
            components.par_iter_mut().for_each_init(
                || results.borrow_local_mut(),
                |output, (entity, plan, component)| {
                    let Some(&index) = indices.get(&entity) else {
                        return;
                    };
                    let request = &requests[index];
                    if !valid_request(Some(plan), request) {
                        return;
                    }
                    let bytes = &request.data[request.start..request.end];
                    if let Some(mut component) = component {
                        match component.decode_into(bytes) {
                            Ok(()) => {
                                component.set_state(BehaviorState::Start);
                                if track_active {
                                    output.push(EnterResult::Active(entity));
                                }
                            }
                            Err(error) => output.push(EnterResult::Error(request.clone(), error)),
                        }
                    } else {
                        match T::decode(bytes) {
                            Ok(value) => output.push(EnterResult::Missing(request.clone(), value)),
                            Err(error) => output.push(EnterResult::Error(request.clone(), error)),
                        }
                    }
                },
            );
            scratch.results.drain_into(&mut scratch.merged);
            for result in scratch.merged.drain(..) {
                match result {
                    EnterResult::Active(entity) => {
                        if let Some(active) = active.as_deref_mut() {
                            active.insert(entity);
                        }
                    }
                    EnterResult::Missing(request, value) => {
                        queue_prepared(&mut commands, request, value)
                    }
                    EnterResult::Error(request, error) => {
                        queue_enter_error(&mut commands, request, error)
                    }
                }
            }
            scratch.pending.clear();
            return;
        }
    }

    for request in scratch.pending.drain(..) {
        let Ok((_, plan, component)) = components.get_mut(request.entity) else {
            continue;
        };
        if !valid_request(Some(plan), &request) {
            continue;
        }
        if let Some(error) = &error {
            let error = error.clone();
            commands.queue(move |world: &mut World| {
                if valid_request(world.get::<Plan>(request.entity), &request) {
                    report_activation_error(world, request.entity, error);
                }
            });
            continue;
        }
        let Some(mut component) = component else {
            match T::decode(&request.data[request.start..request.end]) {
                Ok(value) => queue_prepared(&mut commands, request, value),
                Err(error) => queue_enter_error(&mut commands, request, error),
            }
            continue;
        };
        match component.decode_into(&request.data[request.start..request.end]) {
            Ok(()) => {
                component.set_state(BehaviorState::Start);
                if let Some(active) = active.as_deref_mut() {
                    active.insert(request.entity);
                }
            }
            Err(error) => {
                commands.queue(move |world: &mut World| {
                    if valid_request(world.get::<Plan>(request.entity), &request) {
                        report_activation_error(world, request.entity, error);
                    }
                });
            }
        }
    }
}

fn queue_prepared<T: RuntimeBehavior>(
    commands: &mut Commands<'_, '_>,
    request: EnterRequest,
    value: T,
) {
    commands.queue(move |world: &mut World| {
        if valid_request(world.get::<Plan>(request.entity), &request) {
            if let Err(error) = crate::behavior::enter_prepared::<T>(
                world,
                request.entity,
                &request.data[request.start..request.end],
                value,
            ) {
                report_activation_error(world, request.entity, error);
            }
        }
    });
}

fn queue_enter_error(commands: &mut Commands<'_, '_>, request: EnterRequest, error: BehaviorError) {
    commands.queue(move |world: &mut World| {
        if valid_request(world.get::<Plan>(request.entity), &request) {
            report_activation_error(world, request.entity, error);
        }
    });
}

fn valid_request(plan: Option<&Plan>, request: &EnterRequest) -> bool {
    plan.is_some_and(|plan| {
        plan.run_id() == Some(request.run_id)
            && plan.current().index as usize == request.phase
            && plan.current().status.is_active()
    })
}
