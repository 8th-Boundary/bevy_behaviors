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

/// Runtime failure associated with an entity-owned plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanFailure {
    /// Entity whose plan failed.
    pub entity: Entity,

    /// Failure reported by the builder, codec, or runtime.
    pub error: BehaviorError,
}

/// Queue of recoverable runtime failures produced by [`crate::BehaviorsPlugin`].
#[derive(Debug, Default, Resource)]
pub struct PlanFailureQueue {
    work: Vec<PlanFailure>,
}

impl PlanFailureQueue {
    /// Drain all pending failures.
    #[inline]
    pub fn drain(&mut self) -> std::vec::Drain<'_, PlanFailure> {
        self.work.drain(..)
    }

    /// Return whether no failures are pending.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.work.is_empty()
    }

    /// Number of pending failures.
    #[inline]
    pub fn len(&self) -> usize {
        self.work.len()
    }

    #[inline]
    pub(crate) fn enqueue(&mut self, entity: Entity, error: BehaviorError) {
        self.work.push(PlanFailure { entity, error });
    }
}
