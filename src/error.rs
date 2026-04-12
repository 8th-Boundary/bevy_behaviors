use bevy_ecs::prelude::Entity;
use thiserror::Error;

use crate::BehaviorId;

#[derive(Debug, Error)]
pub enum BehaviorError {
    #[error("behavior kind name is empty or whitespace-only: {name:?}")]
    InvalidKindName { name: String },

    #[error("behavior lane name is empty or whitespace-only: {name:?}")]
    InvalidLaneName { name: String },

    #[error("too many lanes have been registered to fit in a 64-bit mask: {name}")]
    LaneRegistryFull { name: String },

    #[error("duplicate behavior id {id} for {requested}, already registered as {existing}")]
    DuplicateBehaviorId {
        id: BehaviorId,
        existing: &'static str,
        requested: &'static str,
    },

    #[error("behavior meta mismatch for {kind_name} ({id})")]
    BehaviorMetaMismatch {
        id: BehaviorId,
        kind_name: &'static str,
    },

    #[error("behavior {kind_name} ({id}) is missing from the registry")]
    MissingRegistryEntry {
        id: BehaviorId,
        kind_name: &'static str,
    },

    #[error("behavior {kind_name} ({id}) appears more than once in the same phase")]
    DuplicateBehaviorInPhase {
        id: BehaviorId,
        kind_name: &'static str,
    },

    #[error("behavior {kind_name} ({id}) overlaps with existing lanes in the same phase")]
    BehaviorLaneConflict {
        id: BehaviorId,
        kind_name: &'static str,
        lanes: String,
        occupied: String,
    },

    #[error("invalid plan phase index {phase_index}, plan has {phases_len} phases")]
    InvalidPhaseIndex {
        phase_index: usize,
        phases_len: usize,
    },

    #[error("behavior status string is not recognized: {value:?}")]
    InvalidBehaviorStatus { value: String },

    #[error("behavior plan state string is not recognized: {value:?}")]
    InvalidBehaviorPlanState { value: String },

    #[error("behavior component {kind_name} ({id}) is missing on entity {entity:?}")]
    MissingBehaviorComponent {
        entity: Entity,
        id: BehaviorId,
        kind_name: &'static str,
    },

    #[error("behavior type mismatch for {kind_name} ({id})")]
    BehaviorTypeMismatch {
        id: BehaviorId,
        kind_name: &'static str,
    },

    #[error(transparent)]
    Codec(#[from] Box<bincode::ErrorKind>),
}

impl BehaviorError {
    pub(crate) fn duplicate_in_phase(id: BehaviorId, kind_name: &'static str) -> Self {
        Self::DuplicateBehaviorInPhase { id, kind_name }
    }
}
