use bevy_ecs::entity::EntityHashSet;
use bevy_ecs::prelude::Component;
use bevy_ecs::prelude::Resource;
use bevy_ecs::prelude::{Commands, Entity};
use bevy_ecs::system::Command;
use bevy_ecs::world::EntityRef;
use bevy_ecs::world::World;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

use crate::erased::{RuntimeBehavior, SerializedBehavior};
use crate::error::BehaviorError;
use crate::id::BehaviorId;
use crate::lane::LaneMask;
use crate::registry::{BehaviorMeta, BehaviorRegistry};
use crate::{Behavior, BehaviorPlanState, BehaviorStatus};

/// Runtime-only bookkeeping for the currently active phase.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivePhase {
    pub entries: SmallVec<[ActiveEntry; 4]>,
    slot_lookup: SmallVec<[(BehaviorId, usize); 4]>,
    pub remaining: u32,
    pub saw_cancelled: bool,
    pub saw_error: bool,
}

impl ActivePhase {
    fn rebuild_slot_lookup(&mut self) {
        self.slot_lookup.clear();
        self.slot_lookup.reserve(self.entries.len());
        for (index, entry) in self.entries.iter().enumerate() {
            self.slot_lookup.push((entry.id, index));
        }
        self.slot_lookup.sort_unstable_by_key(|(id, _)| *id);
    }

    fn from_runtime_entries(entries: &[RuntimeBehavior]) -> Self {
        let mut active = Self::default();
        active.entries.reserve(entries.len());

        for entry in entries {
            let status = entry.status();
            if !status.is_terminal() {
                active.remaining += 1;
            }
            match status {
                BehaviorStatus::Cancelled => active.saw_cancelled = true,
                BehaviorStatus::Error => active.saw_error = true,
                _ => {}
            }
            active.entries.push(ActiveEntry {
                id: entry.id,
                lanes: entry.lanes,
                status: if status.is_terminal() {
                    status
                } else {
                    BehaviorStatus::Running
                },
            });
        }

        active.rebuild_slot_lookup();
        active
    }

    fn slot_index(&self, id: BehaviorId) -> Option<usize> {
        if self.slot_lookup.len() <= 8 {
            self.slot_lookup
                .iter()
                .find(|(entry_id, _)| *entry_id == id)
                .map(|(_, index)| *index)
        } else {
            self.slot_lookup
                .binary_search_by_key(&id, |(entry_id, _)| *entry_id)
                .ok()
                .map(|index| self.slot_lookup[index].1)
        }
    }

    pub fn outcome(&self) -> Option<BehaviorPlanState> {
        if self.remaining > 0 {
            return None;
        }

        if self.saw_error {
            Some(BehaviorPlanState::Error)
        } else if self.saw_cancelled {
            Some(BehaviorPlanState::Cancelled)
        } else {
            Some(BehaviorPlanState::Success)
        }
    }
}

fn lane_names_to_string(names: &[&'static str]) -> String {
    names.join(" | ")
}

/// Cached status for one active behavior entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveEntry {
    pub id: BehaviorId,
    pub lanes: LaneMask,
    pub status: BehaviorStatus,
}

/// Dirty-entity queue for behavior plan activation and advancement.
#[derive(Debug, Clone, Default, Resource)]
pub struct BehaviorPlanWorkQueue {
    dirty: EntityHashSet,
    work: Vec<Entity>,
}

impl BehaviorPlanWorkQueue {
    pub fn enqueue(&mut self, entity: Entity) -> bool {
        if self.dirty.insert(entity) {
            self.work.push(entity);
            true
        } else {
            false
        }
    }

    pub fn drain(&mut self) -> impl Iterator<Item = Entity> + '_ {
        self.dirty.clear();
        self.work.drain(..)
    }

    pub fn is_empty(&self) -> bool {
        self.work.is_empty()
    }
}

/// Queue of plans that reached a terminal state and may need follow-up work.
#[derive(Debug, Clone, Default, Resource)]
pub struct BehaviorPlanCompletionQueue {
    work: Vec<Entity>,
}

impl BehaviorPlanCompletionQueue {
    pub fn enqueue(&mut self, entity: Entity) {
        self.work.push(entity);
    }

    pub fn drain(&mut self) -> std::vec::Drain<'_, Entity> {
        self.work.drain(..)
    }

    pub fn is_empty(&self) -> bool {
        self.work.is_empty()
    }
}

/// Runtime phase composed of runtime behavior snapshots.
#[derive(Debug, Clone, Default)]
pub struct RuntimePhase {
    pub entries: SmallVec<[RuntimeBehavior; 4]>,
    used_lane_names: SmallVec<[&'static str; 4]>,
}

impl RuntimePhase {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn builder() -> PhaseBuilder {
        PhaseBuilder::new()
    }

    fn push_runtime(&mut self, entry: RuntimeBehavior) -> Result<(), BehaviorError> {
        if self.entries.iter().any(|existing| existing.id == entry.id) {
            return Err(BehaviorError::duplicate_in_phase(
                entry.id,
                entry.meta.kind_name,
            ));
        }

        if self
            .used_lane_names
            .iter()
            .any(|used| entry.meta.lane_names.contains(used))
        {
            return Err(BehaviorError::BehaviorLaneConflict {
                id: entry.id,
                kind_name: entry.meta.kind_name,
                lanes: lane_names_to_string(entry.meta.lane_names),
                occupied: lane_names_to_string(self.used_lane_names.as_slice()),
            });
        }

        self.used_lane_names
            .extend(entry.meta.lane_names.iter().copied());
        self.entries.push(entry);
        Ok(())
    }

    pub fn add<T>(&mut self, value: T) -> Result<&mut Self, BehaviorError>
    where
        T: Behavior,
    {
        let meta = BehaviorMeta::for_type::<T>()?;
        let entry = RuntimeBehavior::with_meta(meta, value)?;
        self.push_runtime(entry)?;
        Ok(self)
    }

    pub fn add_with_registry<T>(
        &mut self,
        registry: &BehaviorRegistry,
        value: T,
    ) -> Result<&mut Self, BehaviorError>
    where
        T: Behavior,
    {
        let meta = BehaviorMeta::for_type::<T>()?;
        let resolved =
            registry
                .meta(meta.id)
                .copied()
                .ok_or(BehaviorError::MissingRegistryEntry {
                    id: meta.id,
                    kind_name: meta.kind_name,
                })?;

        if resolved.kind_name != meta.kind_name || resolved.lane_names != meta.lane_names {
            return Err(BehaviorError::BehaviorMetaMismatch {
                id: meta.id,
                kind_name: meta.kind_name,
            });
        }

        let entry = RuntimeBehavior::with_meta(resolved, value)?;
        self.push_runtime(entry)?;
        Ok(self)
    }

    pub fn validate(&self, registry: &BehaviorRegistry) -> Result<(), BehaviorError> {
        registry.validate_phase_entries(&self.entries)
    }

    pub fn build_active_phase(&self) -> ActivePhase {
        ActivePhase::from_runtime_entries(&self.entries)
    }

    pub fn serialize(&self) -> Result<SerializedPhase, BehaviorError> {
        let mut entries = Vec::with_capacity(self.entries.len());
        for entry in &self.entries {
            entries.push(entry.to_serialized()?);
        }
        Ok(SerializedPhase { entries })
    }

    pub fn compile(self, registry: &mut BehaviorRegistry) -> Result<Self, BehaviorError> {
        let mut phase = self;
        for entry in &mut phase.entries {
            entry.resolve_lanes(registry)?;
        }
        #[cfg(debug_assertions)]
        registry.validate_phase_entries(&phase.entries)?;
        Ok(phase)
    }
}

/// Flat index range for one runtime phase inside a plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhaseRange {
    pub start: usize,
    pub len: usize,
}

impl PhaseRange {
    #[inline]
    pub const fn end(self) -> usize {
        self.start + self.len
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.len == 0
    }
}

/// Runtime plan composed of flat runtime behaviors and phase ranges.
#[derive(Debug, Clone, Default)]
pub struct RuntimePlan {
    pub entries: Vec<RuntimeBehavior>,
    pub phases: SmallVec<[PhaseRange; 8]>,
}

impl RuntimePlan {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn builder() -> PlanBuilder {
        PlanBuilder::new()
    }

    pub fn phase_count(&self) -> usize {
        self.phases.len()
    }

    pub fn phase_range(&self, index: usize) -> Option<PhaseRange> {
        self.phases.get(index).copied()
    }

    pub fn phase_entries(&self, index: usize) -> Option<&[RuntimeBehavior]> {
        let range = self.phase_range(index)?;
        self.entries.get(range.start..range.end())
    }

    pub fn push_phase(&mut self, phase: RuntimePhase) -> &mut Self {
        let start = self.entries.len();
        self.entries.reserve(phase.entries.len());
        self.entries.extend(phase.entries);
        self.phases.push(PhaseRange {
            start,
            len: self.entries.len() - start,
        });
        self
    }

    pub fn validate(&self, registry: &BehaviorRegistry) -> Result<(), BehaviorError> {
        for (phase_index, phase) in self.phases.iter().enumerate() {
            registry.validate_phase_entries(self.entries.get(phase.start..phase.end()).ok_or(
                BehaviorError::InvalidPhaseIndex {
                    phase_index,
                    phases_len: self.phases.len(),
                },
            )?)?;
        }
        Ok(())
    }

    pub fn compile(self, registry: &mut BehaviorRegistry) -> Result<Self, BehaviorError> {
        let mut plan = self;
        for entry in &mut plan.entries {
            entry.resolve_lanes(registry)?;
        }
        #[cfg(debug_assertions)]
        {
            for (phase_index, phase) in plan.phases.iter().enumerate() {
                let entries = plan.entries.get(phase.start..phase.end()).ok_or(
                    BehaviorError::InvalidPhaseIndex {
                        phase_index,
                        phases_len: plan.phases.len(),
                    },
                )?;
                registry.validate_phase_entries(entries)?;
            }
        }
        Ok(plan)
    }

    pub fn serialize(&self) -> Result<SerializedPlan, BehaviorError> {
        let mut phases = Vec::with_capacity(self.phases.len());
        for (phase_index, phase) in self.phases.iter().enumerate() {
            let entries = self
                .entries
                .get(phase.start..phase.end())
                .ok_or(BehaviorError::InvalidPhaseIndex {
                    phase_index,
                    phases_len: self.phases.len(),
                })?
                .iter()
                .map(|entry| entry.to_serialized())
                .collect::<Result<Vec<_>, _>>()?;
            phases.push(SerializedPhase { entries });
        }
        Ok(SerializedPlan { phases })
    }
}

/// Authoring alias for the runtime plan type.
pub type Plan = RuntimePlan;

/// Authoring alias for the runtime phase type.
pub type Phase = RuntimePhase;

/// Builder for a phase.
#[derive(Debug, Default)]
pub struct PhaseBuilder {
    phase: RuntimePhase,
}

impl PhaseBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add<T>(&mut self, value: T) -> Result<&mut Self, BehaviorError>
    where
        T: Behavior,
    {
        self.phase.add(value)?;
        Ok(self)
    }

    pub fn add_with_registry<T>(
        &mut self,
        registry: &BehaviorRegistry,
        value: T,
    ) -> Result<&mut Self, BehaviorError>
    where
        T: Behavior,
    {
        self.phase.add_with_registry(registry, value)?;
        Ok(self)
    }

    pub fn build(self) -> RuntimePhase {
        self.phase
    }
}

/// Builder for a plan.
#[derive(Debug, Default)]
pub struct PlanBuilder {
    plan: RuntimePlan,
}

impl PlanBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn phase<F>(&mut self, build: F) -> Result<&mut Self, BehaviorError>
    where
        F: FnOnce(&mut PhaseBuilder) -> Result<(), BehaviorError>,
    {
        let mut builder = PhaseBuilder::new();
        build(&mut builder)?;
        self.plan.push_phase(builder.build());
        Ok(self)
    }

    pub fn build(self) -> Result<RuntimePlan, BehaviorError> {
        Ok(self.plan)
    }
}

/// Serialized phase composed of serialized behavior snapshots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SerializedPhase {
    pub entries: Vec<SerializedBehavior>,
}

impl SerializedPhase {
    pub fn compile(self, registry: &mut BehaviorRegistry) -> Result<RuntimePhase, BehaviorError> {
        let mut phase = RuntimePhase::new();
        for entry in self.entries {
            phase.push_runtime(entry.compile(registry)?)?;
        }

        #[cfg(debug_assertions)]
        registry.validate_phase_entries(&phase.entries)?;
        Ok(phase)
    }
}

/// Serialized plan composed of serialized phases.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SerializedPlan {
    pub phases: Vec<SerializedPhase>,
}

impl SerializedPlan {
    pub fn compile(self, registry: &mut BehaviorRegistry) -> Result<RuntimePlan, BehaviorError> {
        let total_entries = self
            .phases
            .iter()
            .map(|phase| phase.entries.len())
            .sum::<usize>();
        let mut plan = RuntimePlan::new();
        plan.entries.reserve(total_entries);
        plan.phases.reserve(self.phases.len());
        for phase in self.phases {
            plan.push_phase(phase.compile(registry)?);
        }
        Ok(plan)
    }
}

/// Serialized queue-plan component state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SerializedBehaviorPlan {
    pub plan: SerializedPlan,
    pub phase_index: usize,
    pub state: BehaviorPlanState,
    pub active_phase: Option<ActivePhase>,
}

struct ApplyRuntimePhase {
    entity: Entity,
    entries: SmallVec<[RuntimeBehavior; 4]>,
}

impl Command for ApplyRuntimePhase {
    fn apply(self, world: &mut World) {
        let Ok(mut entity) = world.get_entity_mut(self.entity) else {
            panic!(
                "failed to apply behavior phase during activation: entity {:?} no longer exists",
                self.entity
            );
        };

        for entry in self.entries {
            let id = entry.id;
            let kind_name = entry.meta.kind_name;
            let meta = entry.meta;
            if let Err(error) = entity.reborrow_scope(|entity| (meta.apply_runtime)(entity, entry))
            {
                panic!(
                    "failed to apply behavior {} ({}) during activation: {error}",
                    kind_name, id
                );
            }
        }
    }
}

/// Runtime behavior-plan component.
#[derive(Debug, Clone, Component)]
pub struct BehaviorPlan {
    pub plan: RuntimePlan,
    pub phase_index: usize,
    pub state: BehaviorPlanState,
    pub active_phase: Option<ActivePhase>,
}

impl BehaviorPlan {
    pub fn new(plan: RuntimePlan) -> Self {
        Self {
            plan,
            phase_index: 0,
            state: BehaviorPlanState::Idle,
            active_phase: None,
        }
    }

    pub fn reset_runtime(&mut self) {
        self.phase_index = 0;
        self.state = BehaviorPlanState::Idle;
        self.active_phase = None;
    }

    pub fn to_serialized(&self) -> Result<SerializedBehaviorPlan, BehaviorError> {
        Ok(SerializedBehaviorPlan {
            plan: self.plan.serialize()?,
            phase_index: self.phase_index,
            state: self.state,
            active_phase: self.active_phase.clone(),
        })
    }

    pub fn from_serialized(
        serialized: SerializedBehaviorPlan,
        registry: &mut BehaviorRegistry,
    ) -> Result<Self, BehaviorError> {
        let plan = serialized.plan.compile(registry)?;
        if serialized.phase_index > plan.phase_count() {
            return Err(BehaviorError::InvalidPhaseIndex {
                phase_index: serialized.phase_index,
                phases_len: plan.phase_count(),
            });
        }

        Ok(Self {
            plan,
            phase_index: serialized.phase_index,
            state: serialized.state,
            active_phase: serialized.active_phase,
        })
    }

    pub fn snapshot_active_phase_from_entity(
        &self,
        entity: EntityRef<'_>,
        registry: &BehaviorRegistry,
    ) -> Result<Option<ActivePhase>, BehaviorError> {
        let Some(active) = self.active_phase.as_ref() else {
            return Ok(None);
        };

        let Some(phase_entries) = self.plan.phase_entries(self.phase_index) else {
            return Err(BehaviorError::InvalidPhaseIndex {
                phase_index: self.phase_index,
                phases_len: self.plan.phase_count(),
            });
        };

        let mut rebuilt = ActivePhase {
            entries: SmallVec::new(),
            slot_lookup: SmallVec::new(),
            remaining: 0,
            saw_cancelled: false,
            saw_error: false,
        };
        rebuilt.entries.reserve(phase_entries.len());

        for entry in phase_entries {
            let meta =
                registry
                    .meta(entry.id)
                    .copied()
                    .ok_or(BehaviorError::MissingRegistryEntry {
                        id: entry.id,
                        kind_name: "<behavior>",
                    })?;

            let status =
                (meta.read_status)(entity).ok_or(BehaviorError::MissingBehaviorComponent {
                    entity: entity.id(),
                    id: entry.id,
                    kind_name: meta.kind_name,
                })?;

            if status.is_active() {
                rebuilt.remaining += 1;
            }
            match status {
                BehaviorStatus::Cancelled => rebuilt.saw_cancelled = true,
                BehaviorStatus::Error => rebuilt.saw_error = true,
                _ => {}
            }
            rebuilt.entries.push(ActiveEntry {
                id: entry.id,
                lanes: entry.lanes,
                status,
            });
        }

        rebuilt.rebuild_slot_lookup();
        debug_assert_eq!(rebuilt.entries.len(), active.entries.len());
        Ok(Some(rebuilt))
    }

    pub fn rebuild_active_phase_from_entity(
        &mut self,
        entity: EntityRef<'_>,
        registry: &BehaviorRegistry,
    ) -> Result<(), BehaviorError> {
        let Some(snapshot) = self.snapshot_active_phase_from_entity(entity, registry)? else {
            return Ok(());
        };

        if let Some(active) = self.active_phase.as_mut() {
            *active = snapshot;
        }
        self.state = BehaviorPlanState::Running;
        Ok(())
    }

    pub fn apply_status_change(&mut self, id: BehaviorId, new_status: BehaviorStatus) -> bool {
        debug_assert!(
            !new_status.is_inactive(),
            "behavior status updates must not report Inactive"
        );

        let Some(active_phase) = self.active_phase.as_mut() else {
            return false;
        };

        let Some(slot) = active_phase.slot_index(id) else {
            return false;
        };

        let entry = &mut active_phase.entries[slot];

        let previous = entry.status;
        if !previous.is_active() {
            return true;
        }

        if previous != new_status {
            entry.status = new_status;
        }

        if new_status.is_terminal() && !previous.is_terminal() {
            active_phase.remaining = active_phase.remaining.saturating_sub(1);
            match new_status {
                BehaviorStatus::Cancelled => active_phase.saw_cancelled = true,
                BehaviorStatus::Error => active_phase.saw_error = true,
                _ => {}
            }
        }

        true
    }

    pub fn drive_plan(
        &mut self,
        entity: Entity,
        commands: &mut Commands<'_, '_>,
        allow_idle_start: bool,
    ) -> Result<(), BehaviorError> {
        loop {
            if self.state.is_terminal() && self.active_phase.is_none() {
                return Ok(());
            }

            match self.active_phase.as_ref() {
                Some(active) if active.remaining > 0 => {
                    if self.state != BehaviorPlanState::Running {
                        self.state = BehaviorPlanState::Running;
                    }
                    return Ok(());
                }
                Some(active) => {
                    let outcome = active.outcome().unwrap_or(BehaviorPlanState::Running);
                    self.active_phase = None;
                    match outcome {
                        BehaviorPlanState::Success => {
                            self.phase_index += 1;
                            if self.phase_index >= self.plan.phase_count() {
                                self.state = BehaviorPlanState::Success;
                                return Ok(());
                            }
                            self.state = BehaviorPlanState::Running;
                        }
                        BehaviorPlanState::Cancelled => {
                            self.state = BehaviorPlanState::Cancelled;
                            return Ok(());
                        }
                        BehaviorPlanState::Error => {
                            self.state = BehaviorPlanState::Error;
                            return Ok(());
                        }
                        _ => {
                            self.state = BehaviorPlanState::Running;
                            return Ok(());
                        }
                    }
                }
                None => {
                    if self.phase_index >= self.plan.phase_count() {
                        self.state = BehaviorPlanState::Success;
                        return Ok(());
                    }

                    if self.state == BehaviorPlanState::Idle && !allow_idle_start {
                        return Ok(());
                    }

                    self.activate_current_phase(entity, commands)?;
                    self.state = BehaviorPlanState::Running;
                }
            }
        }
    }

    fn activate_current_phase(
        &mut self,
        entity: Entity,
        commands: &mut Commands<'_, '_>,
    ) -> Result<(), BehaviorError> {
        let phase_entries =
            self.plan
                .phase_entries(self.phase_index)
                .ok_or(BehaviorError::InvalidPhaseIndex {
                    phase_index: self.phase_index,
                    phases_len: self.plan.phase_count(),
                })?;

        let active_phase = ActivePhase::from_runtime_entries(phase_entries);
        let entries = phase_entries
            .iter()
            .cloned()
            .collect::<SmallVec<[RuntimeBehavior; 4]>>();
        commands.queue(ApplyRuntimePhase { entity, entries });

        self.active_phase = Some(active_phase);
        Ok(())
    }
}

impl Default for BehaviorPlan {
    fn default() -> Self {
        Self::new(RuntimePlan::default())
    }
}
