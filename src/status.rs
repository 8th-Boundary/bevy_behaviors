use bevy_ecs::prelude::Component;
use bevy_ecs::prelude::Entity;
use bevy_ecs::system::Command;
use bevy_ecs::world::World;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;
use std::fmt;
use std::str::FromStr;

use crate::plan::{BehaviorPlan, BehaviorPlanWorkQueue};
use crate::BehaviorError;
use crate::BehaviorId;

/// Status change record produced by a behavior system.
#[derive(Clone, Copy, Debug)]
pub struct BehaviorStatusChanged {
    pub entity: Entity,
    pub id: BehaviorId,
    pub new_status: BehaviorStatus,
}

/// Deferred command that applies a batch of behavior status changes.
#[derive(Debug)]
pub struct BehaviorStatusBatch(pub SmallVec<[BehaviorStatusChanged; 16]>);

impl Command for BehaviorStatusBatch {
    fn apply(self, world: &mut World) {
        let mut dirty_entities: SmallVec<[Entity; 16]> = SmallVec::new();
        for message in self.0 {
            let entity = message.entity;
            let changed = {
                let Ok(mut entity) = world.get_entity_mut(entity) else {
                    continue;
                };

                let Some(mut plan) = entity.get_mut::<BehaviorPlan>() else {
                    continue;
                };

                plan.apply_status_change(message.id, message.new_status)
            };

            if changed {
                dirty_entities.push(entity);
            }
        }

        if dirty_entities.is_empty() {
            return;
        }

        let Some(mut queue) = world.get_resource_mut::<BehaviorPlanWorkQueue>() else {
            return;
        };

        for entity in dirty_entities {
            queue.enqueue(entity);
        }
    }
}

/// Legacy marker retained for compatibility with older active-component queries.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BehaviorActive;

/// Component-level lifecycle state.
///
/// Behaviors transition to `Inactive` after they report a terminal result so the
/// component can stay resident without archetype churn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BehaviorStatus {
    Inactive,
    Running,
    Success,
    Cancelled,
    Error,
}

impl BehaviorStatus {
    #[inline]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Running)
    }

    #[inline]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Success | Self::Cancelled | Self::Error)
    }

    #[inline]
    pub const fn is_inactive(self) -> bool {
        matches!(self, Self::Inactive)
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Inactive => "Inactive",
            Self::Running => "Running",
            Self::Success => "Success",
            Self::Cancelled => "Cancelled",
            Self::Error => "Error",
        }
    }
}

impl fmt::Display for BehaviorStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for BehaviorStatus {
    type Err = BehaviorError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let normalized = value.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "inactive" => Ok(Self::Inactive),
            "running" => Ok(Self::Running),
            "success" => Ok(Self::Success),
            "cancelled" | "canceled" => Ok(Self::Cancelled),
            "error" => Ok(Self::Error),
            _ => Err(BehaviorError::InvalidBehaviorStatus {
                value: value.to_string(),
            }),
        }
    }
}

/// Plan-level lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BehaviorPlanState {
    Idle,
    Activating,
    Running,
    Success,
    Cancelled,
    Error,
}

impl BehaviorPlanState {
    #[inline]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Success | Self::Cancelled | Self::Error)
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Activating => "Activating",
            Self::Running => "Running",
            Self::Success => "Success",
            Self::Cancelled => "Cancelled",
            Self::Error => "Error",
        }
    }
}

impl fmt::Display for BehaviorPlanState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for BehaviorPlanState {
    type Err = BehaviorError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let normalized = value.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "idle" => Ok(Self::Idle),
            "activating" => Ok(Self::Activating),
            "running" => Ok(Self::Running),
            "success" => Ok(Self::Success),
            "cancelled" | "canceled" => Ok(Self::Cancelled),
            "error" => Ok(Self::Error),
            _ => Err(BehaviorError::InvalidBehaviorPlanState {
                value: value.to_string(),
            }),
        }
    }
}
