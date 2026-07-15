//! Packed, entity-owned behavior plans for Bevy ECS.
//!
//! See `summary.md` in the crate root for the runtime model and onboarding guide.

#![forbid(unsafe_code)]

extern crate self as bevy_behaviors;

mod behavior;
mod codec;
mod error;
mod plan;
mod plugin;
mod state;

pub mod prelude;

pub use behavior::Behavior;
pub use codec::{align_up, padding_for, push_aligned_bytes, BehaviorFieldCodec};
pub use error::BehaviorError;
pub use plan::{
    BehaviorEntry, Phase, PhaseProgress, PhaseState, Plan, PlanBuilder, PlanCompletionQueue,
    PlanFailure, PlanFailureQueue, PlanState, PlanWorkQueue,
};
pub use plugin::{BehaviorsPlugin, BehaviorsSet};
pub use state::{
    BehaviorPolicy, BehaviorState, BehaviorTransition, BehaviorTransitionBatch, PhaseStatus,
};

#[cfg(feature = "derive")]
pub use bevy_behaviors_derive::Behavior;

#[cfg(feature = "semantics")]
#[doc(hidden)]
pub use bevy_semantics as __bevy_semantics;
