use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum BehaviorError {
    #[error("behavior policy string is not recognized: {value:?}")]
    InvalidBehaviorPolicy { value: String },

    #[error("behavior state string is not recognized: {value:?}")]
    InvalidBehaviorState { value: String },

    #[error("phase status string is not recognized: {value:?}")]
    InvalidPhaseStatus { value: String },

    #[error("plan state string is not recognized: {value:?}")]
    InvalidPlanState { value: String },

    #[error("a behavior phase is already open")]
    PhaseAlreadyOpen,

    #[error("a behavior phase is not open")]
    PhaseNotOpen,

    #[error("behavior type {type_name} appears more than once in the same phase")]
    DuplicateBehaviorTypeInPhase { type_name: &'static str },

    #[error("invalid phase index {index}, plan has {len} phases")]
    InvalidPhaseIndex { index: usize, len: usize },

    #[error("plan data or phase layout exceeds the supported 32-bit limit: {len}")]
    PlanTooLarge { len: usize },

    #[error("phase contains too many behaviors for u16 progress counters: {len}")]
    PhaseTooLarge { len: usize },
}
