use bevy_ecs::entity::{Entity, EntityHashSet};
use bevy_ecs::prelude::Resource;

use crate::error::BehaviorError;

/// Deduplicated queue of plans requiring orchestration work.
#[derive(Debug, Clone, Default, Resource)]
pub struct PlanWorkQueue {
    dirty: EntityHashSet,
    work: Vec<Entity>,
}

impl PlanWorkQueue {
    #[inline]
    pub fn enqueue(&mut self, entity: Entity) -> bool {
        if self.dirty.insert(entity) {
            self.work.push(entity);
            true
        } else {
            false
        }
    }

    #[inline]
    pub fn drain(&mut self) -> impl Iterator<Item = Entity> + '_ {
        self.dirty.clear();
        self.work.drain(..)
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.work.is_empty()
    }

    /// Number of queued entities.
    #[inline]
    pub fn len(&self) -> usize {
        self.work.len()
    }
}

/// Deduplicated queue of plans that reached a terminal state.
#[derive(Debug, Clone, Default, Resource)]
pub struct PlanCompletionQueue {
    dirty: EntityHashSet,
    work: Vec<Entity>,
}

impl PlanCompletionQueue {
    #[inline]
    pub fn enqueue(&mut self, entity: Entity) -> bool {
        if self.dirty.insert(entity) {
            self.work.push(entity);
            true
        } else {
            false
        }
    }

    #[inline]
    pub fn drain(&mut self) -> impl Iterator<Item = Entity> + '_ {
        self.dirty.clear();
        self.work.drain(..)
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.work.is_empty()
    }

    /// Number of queued entities.
    #[inline]
    pub fn len(&self) -> usize {
        self.work.len()
    }
}

/// Internal runtime error associated with an entity-owned plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanError {
    /// Entity whose plan encountered an internal error.
    pub entity: Entity,

    /// Error reported by the builder, codec, registration, or runtime.
    pub error: BehaviorError,
}

/// Queue of recoverable internal errors produced by [`crate::BehaviorsPlugin`].
///
/// Expected gameplay failure is represented by [`crate::PlanState::Failure`]
/// and broadcast through [`crate::PlanOutcome`]; it is not enqueued here.
#[derive(Debug, Default, Resource)]
pub struct PlanErrorQueue {
    work: Vec<PlanError>,
}

impl PlanErrorQueue {
    /// Drain all pending errors.
    #[inline]
    pub fn drain(&mut self) -> std::vec::Drain<'_, PlanError> {
        self.work.drain(..)
    }

    /// Return whether no errors are pending.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.work.is_empty()
    }

    /// Number of pending errors.
    #[inline]
    pub fn len(&self) -> usize {
        self.work.len()
    }

    #[inline]
    pub(crate) fn enqueue(&mut self, entity: Entity, error: BehaviorError) {
        self.work.push(PlanError { entity, error });
    }
}
