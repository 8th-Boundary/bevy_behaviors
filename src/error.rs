use thiserror::Error;

/// Errors produced while building, decoding, or running a behavior plan.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum BehaviorError {
    #[cfg(feature = "semantics")]
    #[error("failed to register semantics for behavior {type_name}: {source}")]
    SemanticRegistration {
        type_name: &'static str,
        #[source]
        source: bevy_semantics::SemanticError,
    },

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

    #[error("invalid behavior index {index}, plan has {len} behaviors")]
    InvalidBehaviorIndex { index: usize, len: usize },

    #[error("behavior at index {index} has a different type than {type_name}")]
    BehaviorTypeMismatch {
        index: usize,
        type_name: &'static str,
    },

    #[error("behavior at index {index} requires {expected} encoded bytes, received {actual}")]
    BehaviorPayloadSizeMismatch {
        index: usize,
        expected: usize,
        actual: usize,
    },

    #[error("plan data or phase layout exceeds the supported 32-bit limit: {len}")]
    PlanTooLarge { len: usize },

    #[error("phase contains too many behaviors for u16 progress counters: {len}")]
    PhaseTooLarge { len: usize },

    #[error(
        "behavior codec buffer is too small while {operation}: needed {needed} bytes, available {available}"
    )]
    CodecBufferTooSmall {
        operation: &'static str,
        needed: usize,
        available: usize,
    },

    #[error("invalid encoded value {value} for {type_name}")]
    InvalidCodecValue { type_name: &'static str, value: u64 },

    #[cfg(feature = "stable_id")]
    #[error("invalid encoded stable ID value {value}")]
    InvalidStableId { value: u128 },

    #[error("encoded behavior string is not valid UTF-8")]
    InvalidUtf8,

    #[error("{type_name} contains too many elements to encode: {len}")]
    CollectionTooLarge { type_name: &'static str, len: usize },

    #[error("integer overflow while {operation}")]
    ArithmeticOverflow { operation: &'static str },

    #[error("cannot reset a plan while it is active")]
    CannotResetActivePlan,

    #[error("invalid behavior transition from {from} to {to}")]
    InvalidBehaviorTransition {
        from: crate::BehaviorState,
        to: crate::BehaviorState,
    },

    #[error("behavior transition source mismatch: expected {expected}, received {received}")]
    BehaviorTransitionSourceMismatch {
        expected: crate::BehaviorState,
        received: crate::BehaviorState,
    },

    #[error("behavior {type_id:?} reported an internal execution error")]
    BehaviorReportedError { type_id: core::any::TypeId },
}
