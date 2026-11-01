use bevy_ecs::entity::Entity;
use bevy_ecs::prelude::{Commands, Component};
use smallvec::SmallVec;
use std::collections::HashMap;
use std::fmt;
use std::num::NonZeroU64;
use std::sync::Arc;

use crate::behavior::BehaviorRuntimeInfo;
use crate::error::BehaviorError;
use crate::lifecycle::{
    EnterRequest, ExitRequest, LifecycleBatches, LifecycleRegistry, PairRequest,
};
pub use crate::state::PlanState;
use crate::state::{BehaviorState, BehaviorTransition, PhaseStatus};

mod builder;
mod commands;
mod queue;

pub use builder::{PlanBuilder, PlanFragmentBuilder};
pub(crate) use commands::ApplyPhaseEnter;
use commands::ApplyPhaseExit;
pub(crate) use commands::{report_activation_error, report_marked_plan_error, report_plan_error};
pub(crate) use queue::EntityWaveSet;
pub use queue::{PlanCompletionQueue, PlanError, PlanErrorQueue, PlanWorkQueue};

/// Runtime-local identity of one execution of an entity-owned plan.
///
/// Cloning or resetting a plan clears this identity. The runtime assigns a new
/// value when the plan is next admitted for execution.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PlanRunId(NonZeroU64);

/// Identifies one behavior slot in a particular execution and phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BehaviorTransitionToken {
    pub(crate) run_id: PlanRunId,
    pub(crate) phase_index: u32,
    pub(crate) slot: u16,
    pub(crate) type_id: core::any::TypeId,
}

impl PlanRunId {
    #[inline]
    pub(crate) const fn from_raw(value: u64) -> Self {
        Self(NonZeroU64::new(value).expect("plan run IDs must be nonzero"))
    }

    /// Return the runtime-local integer representation.
    #[inline]
    pub const fn as_u64(self) -> u64 {
        self.0.get()
    }
}

impl fmt::Display for PlanRunId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.get().fmt(f)
    }
}

/// Metadata locating one encoded behavior in a plan's packed byte storage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BehaviorEntry {
    /// Runtime type of the behavior component.
    pub type_id: core::any::TypeId,

    /// Stable semantic identity of the behavior component.
    #[cfg(feature = "semantics")]
    pub kind: bevy_semantics::Kind,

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

    /// Behaviors that encountered an expected gameplay failure.
    pub failure: u16,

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
            failure: 0,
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
            BehaviorState::Failure => self.failure = self.failure.saturating_add(1),
            BehaviorState::Cancelled => self.cancelled = self.cancelled.saturating_add(1),
            BehaviorState::Error => self.error = self.error.saturating_add(1),
            _ => {}
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct PlanDefinition {
    pub(crate) phases: Arc<[Phase]>,
    pub(crate) behaviors: Arc<[BehaviorEntry]>,
    pub(crate) data: Arc<[u8]>,
    pub(crate) runtime: RuntimeTable,
    pub(crate) wide_slots: Option<Arc<WideSlotIndex>>,
}

pub(crate) struct WideSlotIndex(pub(crate) Vec<Option<HashMap<core::any::TypeId, u16>>>);

#[derive(Clone)]
pub(crate) enum RuntimeTable {
    Direct(Arc<[BehaviorRuntimeInfo]>),
    Compact {
        indices: Arc<[u32]>,
        operations: Arc<[BehaviorRuntimeInfo]>,
    },
}

impl Default for RuntimeTable {
    fn default() -> Self {
        Self::Direct(Arc::default())
    }
}

impl PlanDefinition {
    #[inline]
    fn runtime_at(&self, index: usize) -> Option<BehaviorRuntimeInfo> {
        match &self.runtime {
            RuntimeTable::Direct(runtime) => runtime.get(index).copied(),
            RuntimeTable::Compact {
                indices,
                operations,
            } => indices
                .get(index)
                .and_then(|operation| operations.get(*operation as usize))
                .copied(),
        }
    }
}

/// Immutable packed behavior-plan segment produced by one primitive Think task.
///
/// Fragments preserve phase boundaries and can be appended to a [`PlanBuilder`].
/// Their payload layout uses the same codec and alignment rules as [`Plan`].
#[derive(Clone)]
pub struct PlanFragment {
    phases: Arc<[Phase]>,
    behaviors: Arc<[BehaviorEntry]>,
    data: Arc<[u8]>,
    runtime: Arc<[BehaviorRuntimeInfo]>,
    alignment: usize,
}

impl fmt::Debug for PlanFragment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlanFragment")
            .field("phases", &self.phases)
            .field("behaviors", &self.behaviors)
            .field("data_len", &self.data.len())
            .field("alignment", &self.alignment)
            .finish()
    }
}

impl PlanFragment {
    /// Number of phases contributed by this fragment.
    #[inline]
    pub fn phase_count(&self) -> usize {
        self.phases.len()
    }

    /// Number of behaviors contributed by this fragment.
    #[inline]
    pub fn behavior_count(&self) -> usize {
        self.behaviors.len()
    }

    /// Number of packed payload bytes, including internal alignment padding.
    #[inline]
    pub fn data_len(&self) -> usize {
        self.data.len()
    }

    /// Whether the fragment contributes no phases or behaviors.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.phases.is_empty() && self.behaviors.is_empty()
    }
}

/// Entity-owned runtime plan.
///
/// The baked definition is immutable and reference-counted, so cloning a plan
/// does not copy its encoded payloads. A clone always starts with fresh,
/// inactive runtime state.
#[derive(Component)]
#[component(on_add = enqueue_added_plan)]
pub struct Plan {
    state: PlanState,
    current: PhaseState,
    progress: PhaseProgress,
    definition: Arc<PlanDefinition>,
    current_states: SmallVec<[BehaviorState; 16]>,
    run_id: Option<PlanRunId>,
    outcome_reported: bool,
}

fn enqueue_added_plan(
    mut world: bevy_ecs::world::DeferredWorld<'_>,
    context: bevy_ecs::lifecycle::HookContext,
) {
    if let Some(mut queue) = world.get_resource_mut::<PlanWorkQueue>() {
        queue.enqueue(context.entity);
    }
}

impl Clone for Plan {
    fn clone(&self) -> Self {
        Self {
            state: PlanState::Inactive,
            current: PhaseState::default(),
            progress: PhaseProgress::default(),
            definition: self.definition.clone(),
            current_states: SmallVec::new(),
            run_id: None,
            outcome_reported: false,
        }
    }
}

impl fmt::Debug for Plan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Plan")
            .field("state", &self.state)
            .field("current", &self.current)
            .field("progress", &self.progress)
            .field("run_id", &self.run_id)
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
            definition: Arc::new(PlanDefinition::default()),
            current_states: SmallVec::new(),
            run_id: None,
            outcome_reported: false,
        }
    }

    /// Current plan lifecycle state.
    #[inline]
    pub const fn state(&self) -> PlanState {
        self.state
    }

    /// Runtime identity of the current execution, once admitted.
    #[inline]
    pub const fn run_id(&self) -> Option<PlanRunId> {
        self.run_id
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
        Arc::make_mut(&mut Arc::make_mut(&mut self.definition).data).get_mut(start..end)
    }

    /// Bind a behavior value to a cloned plan while retaining shared topology.
    ///
    /// The encoded size must match the template slot. On error, the plan's
    /// existing payload is left unchanged.
    pub fn bind_behavior<T: crate::Behavior>(
        &mut self,
        index: usize,
        behavior: &T,
    ) -> Result<(), BehaviorError> {
        let entry = *self
            .behavior(index)
            .ok_or(BehaviorError::InvalidBehaviorIndex {
                index,
                len: self.definition.behaviors.len(),
            })?;
        if entry.type_id != core::any::TypeId::of::<T>() {
            return Err(BehaviorError::BehaviorTypeMismatch {
                index,
                type_name: core::any::type_name::<T>(),
            });
        }
        let len = behavior.encode_len();
        if len != entry.len as usize {
            return Err(BehaviorError::BehaviorPayloadSizeMismatch {
                index,
                expected: entry.len as usize,
                actual: len,
            });
        }
        let mut encoded = vec![0; len];
        behavior.encode(&mut encoded)?;
        self.behavior_bytes_mut(index)
            .expect("validated behavior entry")
            .copy_from_slice(&encoded);
        Ok(())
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
        self.run_id = None;
        self.outcome_reported = false;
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

    /// Capture a slot identity to reject delayed results from old runs or phases.
    pub fn transition_token<T: crate::Behavior>(&self) -> Option<BehaviorTransitionToken> {
        if self.current.status.is_terminal() || self.current.status.is_inactive() {
            return None;
        }
        let type_id = core::any::TypeId::of::<T>();
        let slot = match self
            .definition
            .wide_slots
            .as_deref()
            .and_then(|slots| slots.0.get(self.current.index as usize))
        {
            Some(Some(slots)) => usize::from(*slots.get(&type_id)?),
            _ => self.current_phase_behavior_slot(type_id)?,
        };
        Some(BehaviorTransitionToken {
            run_id: self.run_id?,
            phase_index: self.current.index,
            slot: u16::try_from(slot).ok()?,
            type_id,
        })
    }

    pub(crate) fn apply_transition(
        &mut self,
        transition: BehaviorTransition,
    ) -> Result<bool, BehaviorError> {
        if self.current.status.is_terminal() || self.current.status.is_inactive() {
            return Ok(false);
        }

        let Some(slot) = self.current_phase_behavior_slot(transition.type_id) else {
            return Ok(false);
        };
        self.apply_transition_at_slot(transition, slot)
    }

    pub(crate) fn apply_token_transition(
        &mut self,
        transition: BehaviorTransition,
        token: BehaviorTransitionToken,
    ) -> Result<bool, BehaviorError> {
        if self.run_id != Some(token.run_id)
            || self.current.index != token.phase_index
            || self.current.status.is_terminal()
            || self.current.status.is_inactive()
            || transition.type_id != token.type_id
        {
            return Ok(false);
        }
        let slot = usize::from(token.slot);
        let Some(phase) = self.current_phase() else {
            return Ok(false);
        };
        if slot >= phase.len()
            || self.definition.behaviors[phase.start as usize + slot].type_id != token.type_id
        {
            return Ok(false);
        }
        self.apply_transition_at_slot(transition, slot)
    }

    fn apply_transition_at_slot(
        &mut self,
        transition: BehaviorTransition,
        slot: usize,
    ) -> Result<bool, BehaviorError> {
        let Some(previous) = self.current_states.get(slot).copied() else {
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

        if transition.to == BehaviorState::Error {
            return Err(BehaviorError::BehaviorReportedError {
                type_id: transition.type_id,
            });
        }

        self.current_states[slot] = transition.to;

        if transition.to.is_active() {
            return Ok(false);
        }

        if transition.to.is_terminal() {
            self.progress.running = self.progress.running.saturating_sub(1);
            self.progress.record_terminal(transition.to);

            if transition.to == BehaviorState::Failure {
                for state in &mut self.current_states {
                    if state.is_active() {
                        *state = BehaviorState::Cancelled;
                    }
                }
                self.progress.cancelled = self
                    .progress
                    .cancelled
                    .saturating_add(self.progress.running);
                self.progress.running = 0;
            }

            if self.progress.running == 0 {
                self.current.status = self.phase_outcome_status().unwrap_or(PhaseStatus::Running);
            }

            return Ok(self.progress.running == 0);
        }

        Err(BehaviorError::InvalidBehaviorTransition {
            from: previous,
            to: transition.to,
        })
    }

    pub(crate) fn ensure_run_id(&mut self, run_id: PlanRunId) {
        if self.run_id.is_none() {
            self.run_id = Some(run_id);
        }
    }

    pub(crate) fn request_cancellation(&mut self, expected: Option<PlanRunId>) -> bool {
        if expected.is_some_and(|expected| self.run_id != Some(expected)) {
            return false;
        }

        if self.state.is_terminal() || self.current.status.is_terminal() {
            return false;
        }

        if self.definition.phases.is_empty() {
            self.state = PlanState::Cancelled;
            self.current.status = PhaseStatus::Cancelled;
            return true;
        }

        for state in &mut self.current_states {
            if state.is_active() {
                *state = BehaviorState::Cancelled;
            }
        }

        self.progress.cancelled = self
            .progress
            .cancelled
            .saturating_add(self.progress.running);
        self.progress.running = 0;
        self.current.status = self
            .phase_outcome_status()
            .unwrap_or(PhaseStatus::Cancelled);
        true
    }

    pub(crate) fn take_unreported_outcome(&mut self) -> Option<(PlanRunId, PlanState)> {
        if self.outcome_reported || !self.state.is_terminal() {
            return None;
        }

        let run_id = self.run_id?;
        self.outcome_reported = true;
        Some((run_id, self.state))
    }

    pub(crate) fn drive(
        &mut self,
        entity: Entity,
        commands: &mut Commands<'_, '_>,
        tick: u32,
        lifecycle: &LifecycleRegistry,
        batches: &mut LifecycleBatches,
    ) -> Result<(), BehaviorError> {
        loop {
            if self.state.is_terminal() {
                return Ok(());
            }

            if self.current.status.is_terminal() {
                let outcome = self.current.status;
                self.queue_phase_exit(entity, commands, lifecycle, batches)?;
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
                    PhaseStatus::Failure => {
                        self.state = PlanState::Failure;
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

                self.queue_phase_enter(entity, commands, tick, lifecycle, batches)?;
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
        lifecycle: &LifecycleRegistry,
        batches: &mut LifecycleBatches,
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
            if phase.len() == 3
                && lifecycle.has_triples()
                && self.is_typed_phase(phase_index, lifecycle)
            {
                let index = phase.start as usize;
                if let Some(run_id) = self.run_id {
                    batches.push_triple(
                        self.definition.behaviors[index].type_id,
                        self.definition.behaviors[index + 1].type_id,
                        self.definition.behaviors[index + 2].type_id,
                        PairRequest {
                            entity,
                            run_id,
                            phase: phase_index,
                            definition: self.definition.clone(),
                        },
                        false,
                    );
                    return Ok(());
                }
            }
            if phase.len() == 2
                && lifecycle.has_pairs()
                && self.is_typed_phase(phase_index, lifecycle)
            {
                let index = phase.start as usize;
                if let Some(run_id) = self.run_id {
                    batches.push_pair(
                        self.definition.behaviors[index].type_id,
                        self.definition.behaviors[index + 1].type_id,
                        PairRequest {
                            entity,
                            run_id,
                            phase: phase_index,
                            definition: self.definition.clone(),
                        },
                        false,
                    );
                    return Ok(());
                }
            }
            if phase.len() == 1 {
                let index = phase.start as usize;
                if let (Some(entry), Some(runtime), Some(run_id)) = (
                    self.definition.behaviors.get(index),
                    self.definition.runtime_at(index),
                    self.run_id,
                ) {
                    let start = entry.offset as usize;
                    if let Some(end) = start.checked_add(entry.len as usize) {
                        if runtime.state_based && end <= self.definition.data.len() {
                            if let Some(index) = lifecycle.index(entry.type_id) {
                                batches.push(
                                    index,
                                    EnterRequest {
                                        entity,
                                        run_id,
                                        phase: phase_index,
                                        data: self.definition.data.clone(),
                                        start,
                                        end,
                                    },
                                );
                                return Ok(());
                            }
                        }
                    }
                }
            }
            commands.queue(ApplyPhaseEnter {
                entity,
                definition: self.definition.clone(),
                phase_index,
                run_id: self.run_id,
            });
        }

        Ok(())
    }

    fn queue_phase_exit(
        &self,
        entity: Entity,
        commands: &mut Commands<'_, '_>,
        lifecycle: &LifecycleRegistry,
        batches: &mut LifecycleBatches,
    ) -> Result<(), BehaviorError> {
        let phase_index = self.current.index as usize;
        if self.phase(phase_index).is_none() {
            return Err(BehaviorError::InvalidPhaseIndex {
                index: phase_index,
                len: self.definition.phases.len(),
            });
        }

        if !self.current_states.is_empty() {
            if !lifecycle.has_single() && !lifecycle.has_pairs() && !lifecycle.has_triples() {
                commands.queue(ApplyPhaseExit {
                    entity,
                    definition: self.definition.clone(),
                    phase_index,
                    run_id: self.run_id,
                });
                return Ok(());
            }
            let phase = self.phase(phase_index).expect("phase checked above");
            let has_typed_exit = (phase.len() == 1 && lifecycle.has_single())
                || (phase.len() == 2 && lifecycle.has_pairs())
                || (phase.len() == 3 && lifecycle.has_triples());
            let next_is_typed = has_typed_exit
                && (self.current.status != PhaseStatus::Success
                    || phase_index + 1 >= self.definition.phases.len()
                    || self.is_typed_phase(phase_index + 1, lifecycle));
            if phase.len() == 3 && next_is_typed && self.is_typed_phase(phase_index, lifecycle) {
                let index = phase.start as usize;
                if let Some(run_id) = self.run_id {
                    batches.push_triple(
                        self.definition.behaviors[index].type_id,
                        self.definition.behaviors[index + 1].type_id,
                        self.definition.behaviors[index + 2].type_id,
                        PairRequest {
                            entity,
                            run_id,
                            phase: phase_index,
                            definition: self.definition.clone(),
                        },
                        true,
                    );
                    return Ok(());
                }
            }
            if phase.len() == 2 && next_is_typed && self.is_typed_phase(phase_index, lifecycle) {
                let index = phase.start as usize;
                if let Some(run_id) = self.run_id {
                    batches.push_pair(
                        self.definition.behaviors[index].type_id,
                        self.definition.behaviors[index + 1].type_id,
                        PairRequest {
                            entity,
                            run_id,
                            phase: phase_index,
                            definition: self.definition.clone(),
                        },
                        true,
                    );
                    return Ok(());
                }
            }
            if phase.len() == 1 && next_is_typed {
                let index = phase.start as usize;
                if let (Some(entry), Some(runtime), Some(run_id)) = (
                    self.definition.behaviors.get(index),
                    self.definition.runtime_at(index),
                    self.run_id,
                ) {
                    if let Some(index) = lifecycle
                        .index(entry.type_id)
                        .filter(|_| runtime.state_based)
                    {
                        batches.push_exit(index, ExitRequest { entity, run_id });
                        return Ok(());
                    }
                }
            }
            commands.queue(ApplyPhaseExit {
                entity,
                definition: self.definition.clone(),
                phase_index,
                run_id: self.run_id,
            });
        }

        Ok(())
    }

    fn is_typed_phase(&self, index: usize, lifecycle: &LifecycleRegistry) -> bool {
        let Some(phase) = self.definition.phases.get(index) else {
            return false;
        };
        let start = phase.start as usize;
        match phase.len() {
            1 => self
                .definition
                .behaviors
                .get(start)
                .zip(self.definition.runtime_at(start))
                .is_some_and(|(entry, runtime)| {
                    runtime.state_based && lifecycle.contains(entry.type_id)
                }),
            2 => self
                .definition
                .behaviors
                .get(start..start + 2)
                .is_some_and(|entries| {
                    self.definition
                        .runtime_at(start)
                        .is_some_and(|op| op.state_based)
                        && self
                            .definition
                            .runtime_at(start + 1)
                            .is_some_and(|op| op.state_based)
                        && lifecycle.contains_pair(entries[0].type_id, entries[1].type_id)
                }),
            3 => self
                .definition
                .behaviors
                .get(start..start + 3)
                .is_some_and(|entries| {
                    (start..start + 3).all(|index| {
                        self.definition
                            .runtime_at(index)
                            .is_some_and(|op| op.state_based)
                    }) && lifecycle.contains_triple(
                        entries[0].type_id,
                        entries[1].type_id,
                        entries[2].type_id,
                    )
                }),
            _ => false,
        }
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
        } else if self.progress.failure > 0 {
            Some(PhaseStatus::Failure)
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
        (start..end)
            .filter_map(|index| self.definition.runtime_at(index))
            .collect()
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
