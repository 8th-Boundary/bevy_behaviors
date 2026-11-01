use bevy_ecs::entity::Entity;
use bevy_ecs::message::Messages;
use bevy_ecs::system::Command;
use bevy_ecs::world::World;
use smallvec::SmallVec;
use std::sync::Arc;

use crate::behavior::BehaviorRuntimeInfo;
use crate::control::PlanOutcome;
use crate::error::BehaviorError;
use crate::state::BehaviorState;

use super::{Plan, PlanCompletionQueue, PlanDefinition, PlanErrorQueue, PlanRunId};

pub(crate) fn report_plan_error(world: &mut World, entity: Entity, error: BehaviorError) {
    let active_runtime = world
        .get::<Plan>(entity)
        .map(Plan::current_phase_runtime)
        .unwrap_or_default();
    for runtime in active_runtime.into_iter().rev() {
        (runtime.exit)(world, entity);
    }

    record_plan_error(world, entity, error);
}

pub(crate) fn report_marked_plan_error(world: &mut World, entity: Entity, error: BehaviorError) {
    let active_runtime = world
        .get::<Plan>(entity)
        .map(Plan::current_phase_runtime)
        .unwrap_or_default();
    for runtime in active_runtime.into_iter().rev() {
        (runtime.exit)(world, entity);
    }
    record_plan_error_inner(world, entity, error, true);
}

fn record_plan_error(world: &mut World, entity: Entity, error: BehaviorError) {
    record_plan_error_inner(world, entity, error, false);
}

pub(crate) fn report_activation_error(world: &mut World, entity: Entity, error: BehaviorError) {
    record_plan_error(world, entity, error);
}

fn record_plan_error_inner(
    world: &mut World,
    entity: Entity,
    error: BehaviorError,
    already_marked: bool,
) {
    let outcome = if let Ok(mut entity_mut) = world.get_entity_mut(entity) {
        if let Some(mut plan) = entity_mut.get_mut::<Plan>() {
            if !already_marked {
                plan.mark_failed();
            }
            plan.take_unreported_outcome()
        } else {
            None
        }
    } else {
        None
    };

    if let Some(mut errors) = world.get_resource_mut::<PlanErrorQueue>() {
        errors.enqueue(entity, error);
    }
    if let Some(mut completed) = world.get_resource_mut::<PlanCompletionQueue>() {
        completed.enqueue(entity);
    }
    if let Some((run_id, state)) = outcome {
        if let Some(mut outcomes) = world.get_resource_mut::<Messages<PlanOutcome>>() {
            outcomes.write(PlanOutcome::new(entity, run_id, state));
        }
    }
}

pub(crate) struct ApplyPhaseEnter {
    pub(crate) entity: Entity,
    pub(crate) definition: Arc<PlanDefinition>,
    pub(crate) phase_index: usize,
    pub(crate) run_id: Option<PlanRunId>,
}

impl Command for ApplyPhaseEnter {
    type Out = ();

    fn apply(self, world: &mut World) {
        if world.get::<Plan>(self.entity).is_some_and(|plan| {
            plan.run_id() == self.run_id && plan.current().index as usize == self.phase_index
        }) {
            apply_phase_enter(world, self.entity, self.definition, self.phase_index);
        }
    }
}

fn apply_phase_enter(
    world: &mut World,
    entity: Entity,
    definition: Arc<PlanDefinition>,
    phase_index: usize,
) {
    if world.get_entity(entity).is_err() {
        return;
    }

    let Some(phase) = definition.phases.get(phase_index).copied() else {
        record_plan_error(
            world,
            entity,
            BehaviorError::InvalidPhaseIndex {
                index: phase_index,
                len: definition.phases.len(),
            },
        );
        return;
    };

    let start = phase.start as usize;
    let end = phase.end as usize;
    let mut entered = SmallVec::<[BehaviorRuntimeInfo; 8]>::new();

    for index in start..end {
        let Some(entry) = definition.behaviors.get(index) else {
            fail_phase_enter(
                world,
                entity,
                BehaviorError::InvalidPhaseIndex {
                    index: phase_index,
                    len: definition.phases.len(),
                },
                entered,
            );
            return;
        };
        let Some(runtime) = definition.runtime_at(index) else {
            fail_phase_enter(
                world,
                entity,
                BehaviorError::InvalidPhaseIndex {
                    index: phase_index,
                    len: definition.phases.len(),
                },
                entered,
            );
            return;
        };
        let bytes_start = entry.offset as usize;
        let Some(bytes_end) = bytes_start.checked_add(entry.len as usize) else {
            fail_phase_enter(
                world,
                entity,
                BehaviorError::ArithmeticOverflow {
                    operation: "locating a behavior payload",
                },
                entered,
            );
            return;
        };
        let Some(bytes) = definition.data.get(bytes_start..bytes_end) else {
            fail_phase_enter(
                world,
                entity,
                BehaviorError::CodecBufferTooSmall {
                    operation: "locating a behavior payload",
                    needed: bytes_end,
                    available: definition.data.len(),
                },
                entered,
            );
            return;
        };

        if let Err(error) = (runtime.enter)(world, entity, bytes, BehaviorState::Start) {
            fail_phase_enter(world, entity, error, entered);
            return;
        }
        entered.push(runtime);
    }
}

fn fail_phase_enter(
    world: &mut World,
    entity: Entity,
    error: BehaviorError,
    entered: SmallVec<[BehaviorRuntimeInfo; 8]>,
) {
    for runtime in entered.into_iter().rev() {
        (runtime.exit)(world, entity);
    }
    record_plan_error(world, entity, error);
}

pub(super) struct ApplyPhaseExit {
    pub(super) entity: Entity,
    pub(super) definition: Arc<PlanDefinition>,
    pub(super) phase_index: usize,
    pub(super) run_id: Option<PlanRunId>,
}

impl Command for ApplyPhaseExit {
    type Out = ();

    fn apply(self, world: &mut World) {
        if !world
            .get::<Plan>(self.entity)
            .is_some_and(|plan| plan.run_id() == self.run_id)
        {
            return;
        }

        let Some(phase) = self.definition.phases.get(self.phase_index).copied() else {
            return;
        };

        let start = phase.start as usize;
        let end = phase.end as usize;

        for index in start..end {
            if self.definition.behaviors.get(index).is_none() {
                return;
            }
            let Some(runtime) = self.definition.runtime_at(index) else {
                return;
            };
            (runtime.exit)(world, self.entity);
        }
    }
}
