use bevy_ecs::entity::Entity;
use bevy_ecs::prelude::World;
use bevy_ecs::system::Command;
use smallvec::SmallVec;
use std::fmt;
use std::str::FromStr;

use crate::error::BehaviorError;
use crate::plan::PlanWorkQueue;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BehaviorPolicy {
    StateBased = 0,
    CompositionBased = 1,
}

impl Default for BehaviorPolicy {
    #[inline]
    fn default() -> Self {
        Self::StateBased
    }
}

impl BehaviorPolicy {
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StateBased => "state_based",
            Self::CompositionBased => "composition_based",
        }
    }
}

impl fmt::Display for BehaviorPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for BehaviorPolicy {
    type Err = BehaviorError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "state_based" | "state-based" | "statebased" => Ok(Self::StateBased),
            "composition_based" | "composition-based" | "compositionbased" => {
                Ok(Self::CompositionBased)
            }
            _ => Err(BehaviorError::InvalidBehaviorPolicy {
                value: value.to_string(),
            }),
        }
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BehaviorState {
    Inactive = 0,
    Start = 1,
    Running = 2,
    Success = 3,
    Cancelled = 4,
    Error = 5,
    Failure = 6,
}

impl Default for BehaviorState {
    #[inline]
    fn default() -> Self {
        Self::Inactive
    }
}

impl BehaviorState {
    #[inline]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Start | Self::Running)
    }

    #[inline]
    pub const fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Success | Self::Cancelled | Self::Error | Self::Failure
        )
    }

    #[inline]
    pub const fn is_inactive(self) -> bool {
        matches!(self, Self::Inactive)
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Inactive => "inactive",
            Self::Start => "start",
            Self::Running => "running",
            Self::Success => "success",
            Self::Cancelled => "cancelled",
            Self::Error => "error",
            Self::Failure => "failure",
        }
    }
}

impl fmt::Display for BehaviorState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for BehaviorState {
    type Err = BehaviorError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "inactive" => Ok(Self::Inactive),
            "start" => Ok(Self::Start),
            "running" => Ok(Self::Running),
            "success" => Ok(Self::Success),
            "cancelled" | "canceled" => Ok(Self::Cancelled),
            "error" => Ok(Self::Error),
            "failure" | "failed" => Ok(Self::Failure),
            _ => Err(BehaviorError::InvalidBehaviorState {
                value: value.to_string(),
            }),
        }
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PhaseStatus {
    Inactive = 0,
    Running = 1,
    Success = 2,
    Cancelled = 3,
    Error = 4,
    Failure = 5,
}

impl Default for PhaseStatus {
    #[inline]
    fn default() -> Self {
        Self::Inactive
    }
}

impl PhaseStatus {
    #[inline]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Running)
    }

    #[inline]
    pub const fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Success | Self::Cancelled | Self::Error | Self::Failure
        )
    }

    #[inline]
    pub const fn is_inactive(self) -> bool {
        matches!(self, Self::Inactive)
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Inactive => "inactive",
            Self::Running => "running",
            Self::Success => "success",
            Self::Cancelled => "cancelled",
            Self::Error => "error",
            Self::Failure => "failure",
        }
    }
}

impl fmt::Display for PhaseStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for PhaseStatus {
    type Err = BehaviorError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "inactive" => Ok(Self::Inactive),
            "running" => Ok(Self::Running),
            "success" => Ok(Self::Success),
            "cancelled" | "canceled" => Ok(Self::Cancelled),
            "error" => Ok(Self::Error),
            "failure" | "failed" => Ok(Self::Failure),
            _ => Err(BehaviorError::InvalidPhaseStatus {
                value: value.to_string(),
            }),
        }
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlanState {
    Inactive = 0,
    Running = 1,
    Success = 2,
    Cancelled = 3,
    Error = 4,
    Failure = 5,
}

impl Default for PlanState {
    #[inline]
    fn default() -> Self {
        Self::Inactive
    }
}

impl PlanState {
    #[inline]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Running)
    }

    #[inline]
    pub const fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Success | Self::Cancelled | Self::Error | Self::Failure
        )
    }

    #[inline]
    pub const fn is_inactive(self) -> bool {
        matches!(self, Self::Inactive)
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Inactive => "inactive",
            Self::Running => "running",
            Self::Success => "success",
            Self::Cancelled => "cancelled",
            Self::Error => "error",
            Self::Failure => "failure",
        }
    }
}

impl fmt::Display for PlanState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for PlanState {
    type Err = BehaviorError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "inactive" => Ok(Self::Inactive),
            "running" => Ok(Self::Running),
            "success" => Ok(Self::Success),
            "cancelled" | "canceled" => Ok(Self::Cancelled),
            "error" => Ok(Self::Error),
            "failure" | "failed" => Ok(Self::Failure),
            _ => Err(BehaviorError::InvalidPlanState {
                value: value.to_string(),
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BehaviorTransition {
    pub entity: Entity,
    pub type_id: core::any::TypeId,
    pub from: BehaviorState,
    pub to: BehaviorState,
}

impl BehaviorTransition {
    #[inline]
    pub const fn new(
        entity: Entity,
        type_id: core::any::TypeId,
        from: BehaviorState,
        to: BehaviorState,
    ) -> Self {
        Self {
            entity,
            type_id,
            from,
            to,
        }
    }
}

/// Deferred batch of component lifecycle transitions.
#[derive(Debug, Default)]
pub struct BehaviorTransitionBatch(SmallVec<[BehaviorTransition; 16]>);

impl BehaviorTransitionBatch {
    /// Construct an empty transition batch.
    #[inline]
    pub const fn new() -> Self {
        Self(SmallVec::new_const())
    }

    /// Append a transition.
    #[inline]
    pub fn push(&mut self, transition: BehaviorTransition) {
        self.0.push(transition);
    }

    /// Remove all transitions while retaining allocated storage.
    #[inline]
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Return whether the batch is empty.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Return the number of transitions in the batch.
    #[inline]
    pub fn len(&self) -> usize {
        self.0.len()
    }
}

impl Extend<BehaviorTransition> for BehaviorTransitionBatch {
    fn extend<T>(&mut self, iter: T)
    where
        T: IntoIterator<Item = BehaviorTransition>,
    {
        self.0.extend(iter);
    }
}

impl FromIterator<BehaviorTransition> for BehaviorTransitionBatch {
    fn from_iter<T>(iter: T) -> Self
    where
        T: IntoIterator<Item = BehaviorTransition>,
    {
        Self(iter.into_iter().collect())
    }
}

impl From<BehaviorTransition> for BehaviorTransitionBatch {
    #[inline]
    fn from(transition: BehaviorTransition) -> Self {
        let mut batch = Self::new();
        batch.push(transition);
        batch
    }
}

impl Command for BehaviorTransitionBatch {
    type Out = ();

    fn apply(self, world: &mut World) {
        let mut dirty_entities: SmallVec<[Entity; 16]> = SmallVec::new();
        let mut errors = SmallVec::<[(Entity, BehaviorError); 4]>::new();

        for transition in self.0 {
            let entity = transition.entity;
            let result = {
                let Ok(mut entity) = world.get_entity_mut(entity) else {
                    continue;
                };

                let Some(mut plan) = entity.get_mut::<crate::plan::Plan>() else {
                    continue;
                };

                plan.apply_transition(transition)
            };

            if result.is_ok() && transition.to.is_terminal() {
                crate::active::remove_terminal(world, transition.type_id, entity);
            }

            match result {
                Ok(true) => dirty_entities.push(entity),
                Ok(false) => {}
                Err(error) => errors.push((entity, error)),
            }
        }

        for (entity, error) in errors {
            crate::plan::report_plan_error(world, entity, error);
        }

        if !dirty_entities.is_empty() {
            let Some(mut queue) = world.get_resource_mut::<PlanWorkQueue>() else {
                return;
            };

            for entity in dirty_entities {
                queue.enqueue(entity);
            }
        }
    }
}
