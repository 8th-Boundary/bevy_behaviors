//! `bevy_behaviors` provides packed, entity-owned behavior plans with batched
//! state transitions and low-overhead phase orchestration.

mod behavior;
mod codec;
mod error;
mod plan;
mod plugin;
mod state;

pub mod prelude;

pub use behavior::{Behavior, BehaviorDescribe};
pub use codec::{align_up, padding_for, push_aligned_bytes, BehaviorFieldCodec};
pub use error::BehaviorError;
pub use plan::{
    BehaviorEntry, Phase, PhaseProgress, PhaseState, Plan, PlanBuilder, PlanCompletionQueue,
    PlanState, PlanWorkQueue,
};
pub use plugin::{BehaviorsPlugin, BehaviorsSet};
pub use state::{
    BehaviorPolicy, BehaviorState, BehaviorTransition, BehaviorTransitionBatch, PhaseCompletion,
    PhaseStatus,
};

#[cfg(feature = "derive")]
pub use bevy_behaviors_derive::Behavior;
