//! Packed, entity-owned behavior plans for Bevy ECS.
//!
//! See `summary.md` in the crate root for the runtime model and onboarding guide.

#![forbid(unsafe_code)]

extern crate self as bevy_behaviors;

mod behavior;
mod codec;
mod control;
mod error;
mod plan;
mod plugin;
#[cfg(feature = "semantics")]
mod semantics;
mod state;

pub mod prelude;

pub use behavior::Behavior;
pub use codec::{align_up, padding_for, push_aligned_bytes, BehaviorFieldCodec};
pub use control::{PlanCancellation, PlanOutcome};
pub use error::BehaviorError;
pub use plan::{
    BehaviorEntry, Phase, PhaseProgress, PhaseState, Plan, PlanBuilder, PlanCompletionQueue,
    PlanError, PlanErrorQueue, PlanFragment, PlanFragmentBuilder, PlanRunId, PlanState,
    PlanWorkQueue,
};
pub use plugin::{BehaviorsPlugin, BehaviorsSet};
#[cfg(feature = "semantics")]
pub use semantics::{
    policy_kind, BehaviorSemanticAppExt, BehaviorSemanticWorldExt, BEHAVIOR, BEHAVIOR_POLICY,
    BEHAVIOR_SEMANTIC_KINDS, COMPOSITION_BASED_POLICY, STATE_BASED_POLICY, USES_POLICY,
};
pub use state::{
    BehaviorPolicy, BehaviorState, BehaviorTransition, BehaviorTransitionBatch, PhaseStatus,
};

#[cfg(feature = "derive")]
pub use bevy_behaviors_derive::Behavior;

#[cfg(feature = "semantics")]
#[doc(hidden)]
pub use bevy_semantics as __bevy_semantics;
