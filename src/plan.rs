use bevy_ecs::entity::Entity;
use bevy_ecs::entity::EntityHashSet;
use bevy_ecs::prelude::{Component, Commands, Resource};
use bevy_ecs::system::Command;
use bevy_ecs::world::World;
use smallvec::SmallVec;
use std::fmt;

use crate::behavior::{behavior_runtime_info, BehaviorRuntimeInfo};
use crate::codec::align_up;
use crate::error::BehaviorError;
use crate::state::{BehaviorState, BehaviorTransition, PhaseStatus};
pub use crate::state::PlanState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BehaviorEntry {
    pub type_id: core::any::TypeId,
    pub offset: u32,
    pub len: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Phase {
    pub start: u32,
    pub end: u32,
}

impl Phase {
    #[inline]
    pub const fn len(self) -> usize {
        (self.end - self.start) as usize
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.start == self.end
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhaseState {
    pub index: u32,
    pub started_tick: u32,
    pub status: PhaseStatus,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhaseProgress {
    pub total: u16,
    pub running: u16,
    pub success: u16,
    pub cancelled: u16,
    pub error: u16,
}

impl PhaseProgress {
    #[inline]
    pub fn new(total: usize) -> Self {
        let total = u16::try_from(total).expect("phase contains too many behaviors for u16");
        Self {
            total,
            running: total,
            success: 0,
            cancelled: 0,
            error: 0,
        }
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
}

#[derive(Debug, Clone, Default, Resource)]
pub struct PlanCompletionQueue {
    work: Vec<Entity>,
}

impl PlanCompletionQueue {
    #[inline]
    pub fn enqueue(&mut self, entity: Entity) {
        self.work.push(entity);
    }

    #[inline]
    pub fn drain(&mut self) -> std::vec::Drain<'_, Entity> {
        self.work.drain(..)
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.work.is_empty()
    }
}

#[derive(Component, Clone)]
pub struct Plan {
    pub state: PlanState,
    pub current: PhaseState,
    pub progress: PhaseProgress,
    pub phases: SmallVec<[Phase; 4]>,
    pub behaviors: SmallVec<[BehaviorEntry; 16]>,
    pub data: Vec<u8>,
    #[doc(hidden)]
    runtime: SmallVec<[BehaviorRuntimeInfo; 16]>,
    #[doc(hidden)]
    current_states: SmallVec<[BehaviorState; 16]>,
}

impl fmt::Debug for Plan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Plan")
            .field("state", &self.state)
            .field("current", &self.current)
            .field("progress", &self.progress)
            .field("phases", &self.phases)
            .field("behaviors", &self.behaviors)
            .field("data_len", &self.data.len())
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
    #[inline]
    pub fn new() -> Self {
        Self {
            state: PlanState::Inactive,
            current: PhaseState::default(),
            progress: PhaseProgress::default(),
            phases: SmallVec::new(),
            behaviors: SmallVec::new(),
            data: Vec::new(),
            runtime: SmallVec::new(),
            current_states: SmallVec::new(),
        }
    }

    #[inline]
    pub fn phase(&self, index: usize) -> Option<&Phase> {
        self.phases.get(index)
    }

    #[inline]
    pub fn current_phase(&self) -> Option<&Phase> {
        self.phase(self.current.index as usize)
    }

    #[inline]
    pub fn behavior(&self, index: usize) -> Option<&BehaviorEntry> {
        self.behaviors.get(index)
    }

    #[inline]
    pub fn behavior_bytes(&self, index: usize) -> Option<&[u8]> {
        let entry = self.behavior(index)?;
        let start = entry.offset as usize;
        let end = start + entry.len as usize;
        self.data.get(start..end)
    }

    #[inline]
    pub fn behavior_bytes_mut(&mut self, index: usize) -> Option<&mut [u8]> {
        let entry = self.behavior(index)?;
        let start = entry.offset as usize;
        let end = start + entry.len as usize;
        self.data.get_mut(start..end)
    }

    #[inline]
    pub fn reset_runtime(&mut self) {
        self.state = PlanState::Inactive;
        self.current = PhaseState::default();
        self.progress = PhaseProgress::default();
        self.current_states.clear();
    }

    #[inline]
    pub fn phase_behavior_count(&self, phase_index: usize) -> usize {
        self.phase(phase_index).map_or(0, |phase| phase.len())
    }

    #[inline]
    pub fn phase_count(&self) -> usize {
        self.phases.len()
    }

    pub(crate) fn apply_transition(&mut self, transition: BehaviorTransition) -> bool {
        if self.current.status.is_terminal() || self.current.status.is_inactive() {
            return false;
        }

        let Some((slot, previous)) = self
            .current_phase_behavior_slot(transition.type_id)
            .and_then(|slot| self.current_states.get(slot).copied().map(|previous| (slot, previous)))
        else {
            return false;
        };

        debug_assert_eq!(
            previous, transition.from,
            "transition source state does not match the tracked behavior state"
        );

        if previous != transition.from {
            return false;
        }

        if previous == transition.to {
            return false;
        }

        if previous.is_terminal() {
            return false;
        }

        self.current_states[slot] = transition.to;

        if transition.to.is_active() {
            return false;
        }

        if transition.to.is_terminal() {
            self.progress.running = self.progress.running.saturating_sub(1);
            self.progress.record_terminal(transition.to);

            if self.progress.running == 0 {
                self.current.status = self.phase_outcome_status().unwrap_or(PhaseStatus::Running);
            }

            return true;
        }

        false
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
                        if next >= self.phases.len() {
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
                if self.current.index as usize >= self.phases.len() {
                    self.state = PlanState::Success;
                    self.current.status = PhaseStatus::Success;
                    return Ok(());
                }

                self.queue_phase_enter(entity, commands, tick)?;
                self.state = PlanState::Running;
                self.current.status = PhaseStatus::Running;

                if self.progress.running == 0 {
                    self.current.status = self.phase_outcome_status().unwrap_or(PhaseStatus::Success);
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
        let phase = self.phase(phase_index).copied().ok_or(BehaviorError::InvalidPhaseIndex {
            index: phase_index,
            len: self.phases.len(),
        })?;

        self.current.started_tick = tick;
        self.progress = PhaseProgress::new(phase.len());
        self.current_states.clear();
        self.current_states
            .extend(core::iter::repeat_n(BehaviorState::Start, phase.len()));

        if !phase.is_empty() {
            commands.queue(ApplyPhaseEnter {
                entity,
                plan: self.clone(),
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
                len: self.phases.len(),
            });
        }

        if !self.current_states.is_empty() {
            commands.queue(ApplyPhaseExit {
                entity,
                plan: self.clone(),
                phase_index,
            });
        }

        Ok(())
    }

    fn current_phase_behavior_slot(&self, type_id: core::any::TypeId) -> Option<usize> {
        let phase = self.current_phase()?;
        let start = phase.start as usize;
        let end = phase.end as usize;

        self.behaviors[start..end]
            .iter()
            .position(|entry| entry.type_id == type_id)
            .map(|offset| offset)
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
}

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

    #[inline]
    pub fn with_phase_capacity(mut self, n: usize) -> Self {
        self.phases.reserve(n);
        self
    }

    #[inline]
    pub fn with_behavior_capacity(mut self, n: usize) -> Self {
        self.behaviors.reserve(n);
        self.runtime.reserve(n);
        self
    }

    #[inline]
    pub fn with_data_capacity(mut self, n: usize) -> Self {
        self.data.reserve(n);
        self
    }

    pub fn begin_phase(&mut self) -> Result<&mut Self, BehaviorError> {
        if self.open_phase_start.is_some() {
            return Err(BehaviorError::PhaseAlreadyOpen);
        }

        self.open_phase_start = Some(self.behaviors.len());
        Ok(self)
    }

    pub fn push_behavior<T>(&mut self, behavior: &T) -> Result<&mut Self, BehaviorError>
    where
        T: crate::Behavior,
    {
        if self.open_phase_start.is_none() {
            return Err(BehaviorError::PhaseNotOpen);
        }

        let phase_start = self.open_phase_start.expect("phase is open");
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
        let start = align_up(self.data.len(), align);
        if start > self.data.len() {
            self.data.resize(start, 0);
        }

        let end = start
            .checked_add(len)
            .ok_or(BehaviorError::PlanTooLarge { len: self.data.len() })?;
        self.data.resize(end, 0);
        behavior.encode(&mut self.data[start..end]);

        let offset = u32::try_from(start).map_err(|_| BehaviorError::PlanTooLarge { len: start })?;
        let len = u32::try_from(len).map_err(|_| BehaviorError::PlanTooLarge { len })?;

        self.behaviors.push(BehaviorEntry {
            type_id: core::any::TypeId::of::<T>(),
            offset,
            len,
        });
        self.runtime.push(behavior_runtime_info::<T>());
        Ok(self)
    }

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

    pub fn build(mut self) -> Result<Plan, BehaviorError> {
        if self.open_phase_start.is_some() {
            self.end_phase()?;
        }

        Ok(Plan {
            state: PlanState::Inactive,
            current: PhaseState::default(),
            progress: PhaseProgress::default(),
            phases: self.phases,
            behaviors: self.behaviors,
            data: self.data,
            runtime: self.runtime,
            current_states: SmallVec::new(),
        })
    }
}

struct ApplyPhaseEnter {
    entity: Entity,
    plan: Plan,
    phase_index: usize,
}

impl Command for ApplyPhaseEnter {
    fn apply(self, world: &mut World) {
        if world.get_entity_mut(self.entity).is_err() {
            panic!(
                "failed to apply behavior phase during activation: entity {:?} no longer exists",
                self.entity
            );
        }

        let phase = self.plan.phases.get(self.phase_index).copied().unwrap_or_else(|| {
            panic!(
                "failed to apply behavior phase during activation: invalid phase index {}",
                self.phase_index
            )
        });

        let start = phase.start as usize;
        let end = phase.end as usize;

        for index in start..end {
            let entry = &self.plan.behaviors[index];
            let runtime = &self.plan.runtime[index];
            debug_assert_eq!(entry.type_id, runtime.type_id);
            let bytes = &self.plan.data[entry.offset as usize..(entry.offset + entry.len) as usize];
            (runtime.enter)(world, self.entity, bytes, BehaviorState::Start);
        }
    }
}

struct ApplyPhaseExit {
    entity: Entity,
    plan: Plan,
    phase_index: usize,
}

impl Command for ApplyPhaseExit {
    fn apply(self, world: &mut World) {
        if world.get_entity_mut(self.entity).is_err() {
            return;
        }

        let Some(phase) = self.plan.phases.get(self.phase_index).copied() else {
            return;
        };

        let start = phase.start as usize;
        let end = phase.end as usize;

        for index in start..end {
            let entry = &self.plan.behaviors[index];
            let runtime = &self.plan.runtime[index];
            debug_assert_eq!(entry.type_id, runtime.type_id);
            (runtime.exit)(world, self.entity);
        }
    }
}
