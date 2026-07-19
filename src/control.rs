use bevy_ecs::prelude::{Entity, Message};

use crate::{PlanRunId, PlanState};

/// Request orchestration-level cancellation of an entity-owned plan.
///
/// Untargeted requests cancel whichever nonterminal plan is current when the
/// request is processed. Use [`PlanCancellation::for_run`] when a delayed
/// request must not cancel a replacement plan on the same entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Message)]
pub struct PlanCancellation {
    /// Entity that owns the plan.
    pub entity: Entity,

    /// Optional runtime execution that must still be current.
    pub run_id: Option<PlanRunId>,
}

impl PlanCancellation {
    /// Cancel the entity's current nonterminal plan.
    #[inline]
    pub const fn new(entity: Entity) -> Self {
        Self {
            entity,
            run_id: None,
        }
    }

    /// Cancel only the specified runtime execution.
    #[inline]
    pub const fn for_run(entity: Entity, run_id: PlanRunId) -> Self {
        Self {
            entity,
            run_id: Some(run_id),
        }
    }
}

/// Broadcast snapshot of one plan execution reaching a terminal state.
///
/// Unlike [`crate::PlanCompletionQueue`], messages can be consumed by multiple
/// independent [`bevy_ecs::message::MessageReader`]s without one consumer
/// removing the outcome for the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Message)]
pub struct PlanOutcome {
    /// Entity that owns the plan.
    pub entity: Entity,

    /// Runtime execution that completed.
    pub run_id: PlanRunId,

    /// Terminal state captured when the outcome was published.
    pub state: PlanState,
}

impl PlanOutcome {
    #[inline]
    pub(crate) const fn new(entity: Entity, run_id: PlanRunId, state: PlanState) -> Self {
        Self {
            entity,
            run_id,
            state,
        }
    }
}
