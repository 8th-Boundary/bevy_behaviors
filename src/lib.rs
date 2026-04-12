//! `bevy_behaviors` stages runtime component behaviors in ordered phases and
//! advances them through buffered status changes between activation passes.

use bevy_ecs::component::{Component, Mutable};
use serde::{de::DeserializeOwned, Serialize};

mod erased;
mod error;
mod id;
mod lane;
mod plan;
mod plugin;
mod registry;
mod status;

pub mod prelude;

pub use erased::{RuntimeBehavior, SerializedBehavior};
pub use error::BehaviorError;
pub use id::BehaviorId;
pub use lane::{LaneLabel, LaneMask, LaneMaskExt, LaneRegistry};
pub use plan::{
    ActiveEntry, ActivePhase, BehaviorPlan, BehaviorPlanCompletionQueue, BehaviorPlanWorkQueue,
    Phase, PhaseBuilder, Plan, PlanBuilder, RuntimePhase, RuntimePlan, SerializedBehaviorPlan,
    SerializedPhase, SerializedPlan,
};
pub use plugin::{BehaviorsPlugin, BehaviorsSet};
pub use registry::{BehaviorMeta, BehaviorRegistry};
pub use status::{
    BehaviorActive, BehaviorPlanState, BehaviorStatus, BehaviorStatusBatch, BehaviorStatusChanged,
};

#[cfg(feature = "derive")]
pub use bevy_behaviors_derive::{behavior_component, Behavior};

#[cfg(feature = "semantics")]
pub use bevy_semantics::Kind as SemanticsKind;

#[cfg(feature = "toggleables")]
pub use bevy_toggleables::ToggleableComponent;

/// A Bevy component that can be staged in behavior phases.
pub trait Behavior:
    Component<Mutability = Mutable> + Clone + Serialize + DeserializeOwned + Send + Sync + 'static
{
    /// Canonical stable schema name for this behavior type.
    const KIND_NAME: &'static str;

    /// Canonical stable numeric id for this behavior type.
    const KIND_ID: BehaviorId;

    /// Canonical lane names this behavior occupies.
    const LANE_NAMES: &'static [&'static str];

    /// Return the lifecycle status stored in the component.
    fn status(&self) -> BehaviorStatus;

    /// Update the lifecycle status stored in the component.
    fn set_status(&mut self, status: BehaviorStatus);

    /// Return the stable behavior id for this type.
    #[inline]
    fn id() -> BehaviorId
    where
        Self: Sized,
    {
        Self::KIND_ID
    }
}

/// Optional human-readable description for a behavior instance.
pub trait BehaviorDescribe {
    fn describe(&self) -> String;
}

#[macro_export]
macro_rules! phase {
    ($($behavior:expr),* $(,)?) => {{
        let mut __phase = $crate::Phase::builder();
        $(
            __phase.add($behavior)?;
        )*
        Ok::<$crate::Phase, $crate::BehaviorError>(__phase.build())
    }};
}

#[macro_export]
macro_rules! plan {
    ($($phase:expr),* $(,)?) => {{
        let mut __plan = $crate::Plan::new();
        $(
            __plan.push_phase($phase?);
        )*
        Ok::<$crate::Plan, $crate::BehaviorError>(__plan)
    }};
}
