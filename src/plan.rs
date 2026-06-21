use bevy_ecs::entity::Entity;
use bevy_ecs::entity::EntityHashSet;
use bevy_ecs::prelude::{Commands, Component, Resource};
use bevy_ecs::system::Command;
use bevy_ecs::world::World;
use smallvec::SmallVec;
use std::fmt;
use std::sync::Arc;

use crate::behavior::{behavior_runtime_info, BehaviorRuntimeInfo};
use crate::codec::checked_align_up;
use crate::error::BehaviorError;
pub use crate::state::PlanState;
use crate::state::{BehaviorState, BehaviorTransition, PhaseStatus};

/// Metadata locating one encoded behavior in a plan's packed byte storage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BehaviorEntry {
    /// Runtime type of the behavior component.
    pub type_id: core::any::TypeId,

    /// Byte offset in the plan's packed data.
    pub offset: u32,

    /// Encoded payload length.
    pub len: u32,
}

/// Contiguous range of behavior entries that run concurrently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Phase {
    /// Inclusive behavior-entry index.
    pub start: u32,

    /// Exclusive behavior-entry index.
    pub end: u32,
}

impl Phase {
    #[inline]
    pub const fn len(self) -> usize {
        self.end.saturating_sub(self.start) as usize
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.start == self.end
    }
}

/// Runtime cursor and lifecycle state for the current phase.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhaseState {
    /// Current phase index.
    pub index: u32,

    /// Plan-clock tick on which this phase started.
    pub started_tick: u32,

    /// Current phase lifecycle.
    pub status: PhaseStatus,
}

/// Incremental completion counters for the current phase.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhaseProgress {
    /// Total behaviors in the phase.
    pub total: u16,

    /// Behaviors that have not reached a terminal state.
    pub running: u16,

    /// Behaviors that completed successfully.
    pub success: u16,

    /// Behaviors that were cancelled.
    pub cancelled: u16,

    /// Behaviors that failed.
    pub error: u16,
}

impl PhaseProgress {
    #[inline]
    pub fn new(total: usize) -> Result<Self, BehaviorError> {
        let total =
            u16::try_from(total).map_err(|_| BehaviorError::PhaseTooLarge { len: total })?;
        Ok(Self {
            total,
            running: total,
            success: 0,
            cancelled: 0,
            error: 0,
        })
    }

    #[inline]
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    #[inline]
    pub fn record_terminal(&mut self, state: BehaviorState) {
        match state {
            BehaviorState::Success => self.success = self.success.saturating_add(1),
            BehaviorState::Cancelled => self.cancelled = self.cancelled.saturating_add(1),
            BehaviorState::Error => self.error = self.error.saturating_add(1),
            _ => {}
        }
    }
}

/// Deduplicated queue of plans requiring orchestration work.
#[derive(Debug, Clone, Default, Resource)]
pub struct PlanWorkQueue {
    dirty: EntityHashSet,
    work: Vec<Entity>,
}

impl PlanWorkQueue {
    #[inline]
    pub fn enqueue(&mut self, entity: Entity) -> bool {
        if self.dirty.insert(entity) {
            self.work.push(entity);
            true
        } else {
            false
        }
    }

    #[inline]
    pub fn drain(&mut self) -> impl Iterator<Item = Entity> + '_ {
        self.dirty.clear();
        self.work.drain(..)
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.work.is_empty()
    }

    /// Number of queued entities.
    #[inline]
    pub fn len(&self) -> usize {
        self.work.len()
    }
}

/// Deduplicated queue of plans that reached a terminal state.
#[derive(Debug, Clone, Default, Resource)]
pub struct PlanCompletionQueue {
    dirty: EntityHashSet,
    work: Vec<Entity>,
}

impl PlanCompletionQueue {
    #[inline]
    pub fn enqueue(&mut self, entity: Entity) -> bool {
        if self.dirty.insert(entity) {
            self.work.push(entity);
            true
        } else {
            false
        }
    }

    #[inline]
    pub fn drain(&mut self) -> impl Iterator<Item = Entity> + '_ {
        self.dirty.clear();
        self.work.drain(..)
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.work.is_empty()
    }

    /// Number of queued entities.
    #[inline]
    pub fn len(&self) -> usize {
        self.work.len()
    }
}

/// Runtime failure associated with an entity-owned plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanFailure {
    /// Entity whose plan failed.
    pub entity: Entity,

    /// Failure reported by the builder, codec, or runtime.
    pub error: BehaviorError,
}

/// Queue of recoverable runtime failures produced by [`crate::BehaviorsPlugin`].
#[derive(Debug, Default, Resource)]
pub struct PlanFailureQueue {
    work: Vec<PlanFailure>,
}

impl PlanFailureQueue {
    /// Drain all pending failures.
    #[inline]
    pub fn drain(&mut self) -> std::vec::Drain<'_, PlanFailure> {
        self.work.drain(..)
    }

    /// Return whether no failures are pending.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.work.is_empty()
    }

    /// Number of pending failures.
    #[inline]
    pub fn len(&self) -> usize {
        self.work.len()
    }

    #[inline]
    pub(crate) fn enqueue(&mut self, entity: Entity, error: BehaviorError) {
        self.work.push(PlanFailure { entity, error });
    }
}

#[derive(Clone, Default)]
struct PlanDefinition {
    phases: Arc<[Phase]>,
    behaviors: Arc<[BehaviorEntry]>,
    data: Arc<[u8]>,
    runtime: Arc<[BehaviorRuntimeInfo]>,
}

/// Entity-owned runtime plan.
///
/// The baked definition is immutable and reference-counted, so cloning a plan
/// does not copy its encoded payloads. A clone always starts with fresh,
/// inactive runtime state.
#[derive(Component)]
pub struct Plan {
    state: PlanState,
    current: PhaseState,
    progress: PhaseProgress,
    definition: PlanDefinition,
    current_states: SmallVec<[BehaviorState; 16]>,
}

impl Clone for Plan {
    fn clone(&self) -> Self {
        Self {
            state: PlanState::Inactive,
            current: PhaseState::default(),
            progress: PhaseProgress::default(),
            definition: self.definition.clone(),
            current_states: SmallVec::new(),
        }
    }
}

impl fmt::Debug for Plan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Plan")
            .field("state", &self.state)
            .field("current", &self.current)
            .field("progress", &self.progress)
            .field("phases", &self.definition.phases)
            .field("behaviors", &self.definition.behaviors)
            .field("data_len", &self.definition.data.len())
            .finish()
    }
}

impl Default for Plan {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl Plan {
    /// Construct an empty plan.
    #[inline]
    pub fn new() -> Self {
        Self {
            state: PlanState::Inactive,
            current: PhaseState::default(),
            progress: PhaseProgress::default(),
            definition: PlanDefinition::default(),
            current_states: SmallVec::new(),
        }
    }

    /// Current plan lifecycle state.
    #[inline]
    pub const fn state(&self) -> PlanState {
        self.state
    }

    /// Current phase cursor and lifecycle state.
    #[inline]
    pub const fn current(&self) -> &PhaseState {
        &self.current
    }

    /// Completion counters for the current phase.
    #[inline]
    pub const fn progress(&self) -> &PhaseProgress {
        &self.progress
    }

    /// All baked phase definitions.
    #[inline]
    pub fn phases(&self) -> &[Phase] {
        &self.definition.phases
    }

    /// All baked behavior entries.
    #[inline]
    pub fn behaviors(&self) -> &[BehaviorEntry] {
        &self.definition.behaviors
    }

    /// Packed behavior payload storage.
    #[inline]
    pub fn data(&self) -> &[u8] {
        &self.definition.data
    }

    /// Return a phase by index.
    #[inline]
    pub fn phase(&self, index: usize) -> Option<&Phase> {
        self.definition.phases.get(index)
    }

    /// Return the current phase, if the cursor is in range.
    #[inline]
    pub fn current_phase(&self) -> Option<&Phase> {
        self.phase(self.current.index as usize)
    }

    /// Return a behavior entry by index.
    #[inline]
    pub fn behavior(&self, index: usize) -> Option<&BehaviorEntry> {
        self.definition.behaviors.get(index)
    }

    /// Return the encoded payload for a behavior entry.
    #[inline]
    pub fn behavior_bytes(&self, index: usize) -> Option<&[u8]> {
        let entry = self.behavior(index)?;
        let start = entry.offset as usize;
        let end = start.checked_add(entry.len as usize)?;
        self.definition.data.get(start..end)
    }

    /// Return mutable encoded payload bytes.
    ///
    /// Mutating bytes uses copy-on-write when the plan definition is shared.
    /// The caller must preserve the behavior codec's binary format.
    #[inline]
    pub fn behavior_bytes_mut(&mut self, index: usize) -> Option<&mut [u8]> {
        let entry = *self.behavior(index)?;
        let start = entry.offset as usize;
        let end = start.checked_add(entry.len as usize)?;
        Arc::make_mut(&mut self.definition.data).get_mut(start..end)
    }

    /// Reset a terminal or inactive plan so it can be queued again.
    ///
    /// Active plans must complete or be replaced. Resetting an active
    /// composition-based plan could otherwise leave components resident.
    #[inline]
    pub fn reset_runtime(&mut self) -> Result<(), BehaviorError> {
        if self.state.is_active() || self.current.status.is_active() {
            return Err(BehaviorError::CannotResetActivePlan);
        }

        self.state = PlanState::Inactive;
        self.current = PhaseState::default();
        self.progress = PhaseProgress::default();
        self.current_states.clear();
        Ok(())
    }

    /// Number of behaviors in a phase.
    #[inline]
    pub fn phase_behavior_count(&self, phase_index: usize) -> usize {
        self.phase(phase_index).map_or(0, |phase| phase.len())
    }

    /// Number of phases in this plan.
    #[inline]
    pub fn phase_count(&self) -> usize {
        self.definition.phases.len()
    }

    pub(crate) fn apply_transition(
        &mut self,
        transition: BehaviorTransition,
    ) -> Result<bool, BehaviorError> {
        if self.current.status.is_terminal() || self.current.status.is_inactive() {
            return Ok(false);
        }

        let Some((slot, previous)) = self
            .current_phase_behavior_slot(transition.type_id)
            .and_then(|slot| {
                self.current_states
                    .get(slot)
                    .copied()
                    .map(|previous| (slot, previous))
            })
        else {
            return Ok(false);
        };

        let compatible_active_source =
            previous.is_active() && transition.from.is_active() && transition.to.is_terminal();

        if previous != transition.from && !compatible_active_source {
            return Err(BehaviorError::BehaviorTransitionSourceMismatch {
                expected: previous,
                received: transition.from,
            });
        }

        if previous == transition.to {
            return Ok(false);
        }

        if previous.is_terminal() {
            return Ok(false);
        }

        if transition.to.is_inactive() {
            return Err(BehaviorError::InvalidBehaviorTransition {
                from: previous,
                to: transition.to,
            });
        }

        self.current_states[slot] = transition.to;

        if transition.to.is_active() {
            return Ok(false);
        }

        if transition.to.is_terminal() {
            self.progress.running = self.progress.running.saturating_sub(1);
            self.progress.record_terminal(transition.to);

            if self.progress.running == 0 {
                self.current.status = self.phase_outcome_status().unwrap_or(PhaseStatus::Running);
            }

            return Ok(true);
        }

        Err(BehaviorError::InvalidBehaviorTransition {
            from: previous,
            to: transition.to,
        })
    }

    pub(crate) fn drive(
        &mut self,
        entity: Entity,
        commands: &mut Commands<'_, '_>,
        tick: u32,
    ) -> Result<(), BehaviorError> {
        loop {
            if self.state.is_terminal() {
                return Ok(());
            }

            if self.current.status.is_terminal() {
                let outcome = self.current.status;
                self.queue_phase_exit(entity, commands)?;
                self.current_states.clear();

                match outcome {
                    PhaseStatus::Success => {
                        let next = self.current.index as usize + 1;
                        if next >= self.definition.phases.len() {
                            self.state = PlanState::Success;
                            return Ok(());
                        }

                        self.current.index = next as u32;
                        self.current.started_tick = tick;
                        self.current.status = PhaseStatus::Inactive;
                        self.progress.reset();
                        continue;
                    }
                    PhaseStatus::Cancelled => {
                        self.state = PlanState::Cancelled;
                        return Ok(());
                    }
                    PhaseStatus::Error => {
                        self.state = PlanState::Error;
                        return Ok(());
                    }
                    _ => {
                        self.state = PlanState::Running;
                        self.current.status = PhaseStatus::Running;
                        return Ok(());
                    }
                }
            }

            if self.current.status.is_inactive() {
                if self.current.index as usize >= self.definition.phases.len() {
                    self.state = PlanState::Success;
                    self.current.status = PhaseStatus::Success;
                    return Ok(());
                }

                self.queue_phase_enter(entity, commands, tick)?;
                self.state = PlanState::Running;
                self.current.status = PhaseStatus::Running;

                if self.progress.running == 0 {
                    self.current.status =
                        self.phase_outcome_status().unwrap_or(PhaseStatus::Success);
                    continue;
                }

                return Ok(());
            }

            if self.progress.running > 0 {
                self.state = PlanState::Running;
                self.current.status = PhaseStatus::Running;
                return Ok(());
            }

            self.current.status = self.phase_outcome_status().unwrap_or(PhaseStatus::Running);
        }
    }

    fn queue_phase_enter(
        &mut self,
        entity: Entity,
        commands: &mut Commands<'_, '_>,
        tick: u32,
    ) -> Result<(), BehaviorError> {
        let phase_index = self.current.index as usize;
        let phase = self
            .phase(phase_index)
            .copied()
            .ok_or(BehaviorError::InvalidPhaseIndex {
                index: phase_index,
                len: self.definition.phases.len(),
            })?;

        self.current.started_tick = tick;
        self.progress = PhaseProgress::new(phase.len())?;
        self.current_states.clear();
        self.current_states
            .extend(core::iter::repeat_n(BehaviorState::Start, phase.len()));

        if !phase.is_empty() {
            commands.queue(ApplyPhaseEnter {
                entity,
                definition: self.definition.clone(),
                phase_index,
            });
        }

        Ok(())
    }

    fn queue_phase_exit(
        &self,
        entity: Entity,
        commands: &mut Commands<'_, '_>,
    ) -> Result<(), BehaviorError> {
        let phase_index = self.current.index as usize;
        if self.phase(phase_index).is_none() {
            return Err(BehaviorError::InvalidPhaseIndex {
                index: phase_index,
                len: self.definition.phases.len(),
            });
        }

        if !self.current_states.is_empty() {
            commands.queue(ApplyPhaseExit {
                entity,
                definition: self.definition.clone(),
                phase_index,
            });
        }

        Ok(())
    }

    fn current_phase_behavior_slot(&self, type_id: core::any::TypeId) -> Option<usize> {
        let phase = self.current_phase()?;
        let start = phase.start as usize;
        let end = phase.end as usize;

        self.definition.behaviors[start..end]
            .iter()
            .position(|entry| entry.type_id == type_id)
    }

    fn phase_outcome_status(&self) -> Option<PhaseStatus> {
        if self.progress.running > 0 {
            return None;
        }

        if self.progress.error > 0 {
            Some(PhaseStatus::Error)
        } else if self.progress.cancelled > 0 {
            Some(PhaseStatus::Cancelled)
        } else {
            Some(PhaseStatus::Success)
        }
    }

    fn current_phase_runtime(&self) -> SmallVec<[BehaviorRuntimeInfo; 8]> {
        let Some(phase) = self.current_phase().copied() else {
            return SmallVec::new();
        };
        let start = phase.start as usize;
        let end = phase.end as usize;
        self.definition
            .runtime
            .get(start..end)
            .map_or_else(SmallVec::new, SmallVec::from_slice)
    }

    #[inline]
    pub(crate) fn mark_failed(&mut self) {
        self.state = PlanState::Error;
        self.current.status = PhaseStatus::Error;
        self.current_states.clear();
        self.progress.running = 0;
        self.progress.error = self.progress.error.saturating_add(1);
    }
}

pub(crate) fn report_plan_failure(world: &mut World, entity: Entity, error: BehaviorError) {
    let active_runtime = world
        .get::<Plan>(entity)
        .map(Plan::current_phase_runtime)
        .unwrap_or_default();
    for runtime in active_runtime.into_iter().rev() {
        (runtime.exit)(world, entity);
    }

    if let Ok(mut entity_mut) = world.get_entity_mut(entity) {
        if let Some(mut plan) = entity_mut.get_mut::<Plan>() {
            plan.mark_failed();
        }
    }

    if let Some(mut failures) = world.get_resource_mut::<PlanFailureQueue>() {
        failures.enqueue(entity, error);
    }
    if let Some(mut completed) = world.get_resource_mut::<PlanCompletionQueue>() {
        completed.enqueue(entity);
    }
}

/// Builder that packs behavior payloads into contiguous plan storage.
pub struct PlanBuilder {
    phases: SmallVec<[Phase; 4]>,
    behaviors: SmallVec<[BehaviorEntry; 16]>,
    runtime: SmallVec<[BehaviorRuntimeInfo; 16]>,
    data: Vec<u8>,
    open_phase_start: Option<usize>,
}

impl Default for PlanBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl PlanBuilder {
    /// Construct an empty builder.
    #[inline]
    pub fn new() -> Self {
        Self {
            phases: SmallVec::new(),
            behaviors: SmallVec::new(),
            runtime: SmallVec::new(),
            data: Vec::new(),
            open_phase_start: None,
        }
    }

    /// Reserve phase metadata capacity.
    #[inline]
    pub fn with_phase_capacity(mut self, n: usize) -> Self {
        self.phases.reserve(n);
        self
    }

    /// Reserve behavior metadata capacity.
    #[inline]
    pub fn with_behavior_capacity(mut self, n: usize) -> Self {
        self.behaviors.reserve(n);
        self.runtime.reserve(n);
        self
    }

    /// Reserve packed payload capacity.
    #[inline]
    pub fn with_data_capacity(mut self, n: usize) -> Self {
        self.data.reserve(n);
        self
    }

    /// Begin a new phase.
    pub fn begin_phase(&mut self) -> Result<&mut Self, BehaviorError> {
        if self.open_phase_start.is_some() {
            return Err(BehaviorError::PhaseAlreadyOpen);
        }

        self.open_phase_start = Some(self.behaviors.len());
        Ok(self)
    }

    /// Bake one behavior into the open phase.
    pub fn push_behavior<T>(&mut self, behavior: &T) -> Result<&mut Self, BehaviorError>
    where
        T: crate::Behavior,
    {
        if self.open_phase_start.is_none() {
            return Err(BehaviorError::PhaseNotOpen);
        }

        let phase_start = self.open_phase_start.ok_or(BehaviorError::PhaseNotOpen)?;
        let type_id = core::any::TypeId::of::<T>();
        if self.behaviors[phase_start..]
            .iter()
            .any(|entry| entry.type_id == type_id)
        {
            return Err(BehaviorError::DuplicateBehaviorTypeInPhase {
                type_name: core::any::type_name::<T>(),
            });
        }

        let align = T::ALIGN.max(1);
        let len = behavior.encode_len();
        let original_data_len = self.data.len();
        let start =
            checked_align_up(self.data.len(), align).ok_or(BehaviorError::ArithmeticOverflow {
                operation: "aligning a behavior payload",
            })?;
        let end = start
            .checked_add(len)
            .ok_or(BehaviorError::PlanTooLarge { len })?;
        let offset =
            u32::try_from(start).map_err(|_| BehaviorError::PlanTooLarge { len: start })?;
        let len_u32 = u32::try_from(len).map_err(|_| BehaviorError::PlanTooLarge { len })?;
        u32::try_from(end).map_err(|_| BehaviorError::PlanTooLarge { len: end })?;

        if start > self.data.len() {
            self.data.resize(start, 0);
        }
        self.data.resize(end, 0);
        if let Err(error) = behavior.encode(&mut self.data[start..end]) {
            self.data.truncate(original_data_len);
            return Err(error);
        }

        self.behaviors.push(BehaviorEntry {
            type_id: core::any::TypeId::of::<T>(),
            offset,
            len: len_u32,
        });
        self.runtime.push(behavior_runtime_info::<T>());
        Ok(self)
    }

    /// Finish the open phase.
    pub fn end_phase(&mut self) -> Result<&mut Self, BehaviorError> {
        let Some(start) = self.open_phase_start.take() else {
            return Err(BehaviorError::PhaseNotOpen);
        };

        let end = self.behaviors.len();
        let phase_len = end - start;
        if phase_len > u16::MAX as usize {
            return Err(BehaviorError::PhaseTooLarge { len: phase_len });
        }
        let start = u32::try_from(start).map_err(|_| BehaviorError::PlanTooLarge { len: start })?;
        let end = u32::try_from(end).map_err(|_| BehaviorError::PlanTooLarge { len: end })?;
        self.phases.push(Phase { start, end });
        Ok(self)
    }

    /// Finish any open phase and produce an immutable runtime plan.
    pub fn build(mut self) -> Result<Plan, BehaviorError> {
        if self.open_phase_start.is_some() {
            self.end_phase()?;
        }

        Ok(Plan {
            state: PlanState::Inactive,
            current: PhaseState::default(),
            progress: PhaseProgress::default(),
            definition: PlanDefinition {
                phases: Arc::from(self.phases.into_vec()),
                behaviors: Arc::from(self.behaviors.into_vec()),
                data: Arc::from(self.data),
                runtime: Arc::from(self.runtime.into_vec()),
            },
            current_states: SmallVec::new(),
        })
    }
}

struct ApplyPhaseEnter {
    entity: Entity,
    definition: PlanDefinition,
    phase_index: usize,
}

impl Command for ApplyPhaseEnter {
    type Out = ();

    fn apply(self, world: &mut World) {
        if world.get_entity(self.entity).is_err() {
            return;
        }

        let Some(phase) = self.definition.phases.get(self.phase_index).copied() else {
            report_plan_failure(
                world,
                self.entity,
                BehaviorError::InvalidPhaseIndex {
                    index: self.phase_index,
                    len: self.definition.phases.len(),
                },
            );
            return;
        };

        let start = phase.start as usize;
        let end = phase.end as usize;
        let mut entered = SmallVec::<[BehaviorRuntimeInfo; 8]>::new();

        for index in start..end {
            let Some(entry) = self.definition.behaviors.get(index) else {
                report_plan_failure(
                    world,
                    self.entity,
                    BehaviorError::InvalidPhaseIndex {
                        index: self.phase_index,
                        len: self.definition.phases.len(),
                    },
                );
                return;
            };
            let Some(runtime) = self.definition.runtime.get(index) else {
                report_plan_failure(
                    world,
                    self.entity,
                    BehaviorError::InvalidPhaseIndex {
                        index: self.phase_index,
                        len: self.definition.phases.len(),
                    },
                );
                return;
            };
            debug_assert_eq!(entry.type_id, runtime.type_id);
            let bytes_start = entry.offset as usize;
            let Some(bytes_end) = bytes_start.checked_add(entry.len as usize) else {
                report_plan_failure(
                    world,
                    self.entity,
                    BehaviorError::ArithmeticOverflow {
                        operation: "locating a behavior payload",
                    },
                );
                return;
            };
            let Some(bytes) = self.definition.data.get(bytes_start..bytes_end) else {
                report_plan_failure(
                    world,
                    self.entity,
                    BehaviorError::CodecBufferTooSmall {
                        operation: "locating a behavior payload",
                        needed: bytes_end,
                        available: self.definition.data.len(),
                    },
                );
                return;
            };

            if let Err(error) = (runtime.enter)(world, self.entity, bytes, BehaviorState::Start) {
                for runtime in entered.into_iter().rev() {
                    (runtime.exit)(world, self.entity);
                }
                report_plan_failure(world, self.entity, error);
                return;
            }
            entered.push(*runtime);
        }
    }
}

struct ApplyPhaseExit {
    entity: Entity,
    definition: PlanDefinition,
    phase_index: usize,
}

impl Command for ApplyPhaseExit {
    type Out = ();

    fn apply(self, world: &mut World) {
        if world.get_entity_mut(self.entity).is_err() {
            return;
        }

        let Some(phase) = self.definition.phases.get(self.phase_index).copied() else {
            return;
        };

        let start = phase.start as usize;
        let end = phase.end as usize;

        for index in start..end {
            let Some(entry) = self.definition.behaviors.get(index) else {
                return;
            };
            let Some(runtime) = self.definition.runtime.get(index) else {
                return;
            };
            debug_assert_eq!(entry.type_id, runtime.type_id);
            (runtime.exit)(world, self.entity);
        }
    }
}
