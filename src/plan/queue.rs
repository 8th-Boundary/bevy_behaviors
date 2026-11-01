use bevy_ecs::entity::{Entity, EntityHashSet};
use bevy_ecs::prelude::Resource;

use crate::error::BehaviorError;

// Per-wave membership optimized for the usual densely allocated entity IDs.
// Epochs make clearing independent of capacity. Sparse or recycled IDs with
// the same index in one wave remain correct via the fallback set.
#[derive(Debug, Clone)]
pub(crate) struct EntityWaveSet {
    slots: Vec<Option<(Entity, u64)>>,
    sparse: EntityHashSet,
    epoch: u64,
}

impl Default for EntityWaveSet {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            sparse: EntityHashSet::default(),
            epoch: 1,
        }
    }
}

impl EntityWaveSet {
    pub(crate) fn insert(&mut self, entity: Entity) -> bool {
        let index = entity.index_u32() as usize;
        if index < self.slots.len().saturating_mul(2).saturating_add(1024) && index < 16_000_000 {
            if index >= self.slots.len() {
                self.slots.resize(index + 1, None);
            }
            match self.slots[index] {
                Some((stored, epoch)) if epoch == self.epoch => {
                    if stored == entity {
                        return false;
                    }
                    return self.sparse.insert(entity);
                }
                _ => {
                    // This ID may have entered the sparse set before the dense
                    // range grew during this wave.
                    if !self.sparse.is_empty() && self.sparse.contains(&entity) {
                        return false;
                    }
                    self.slots[index] = Some((entity, self.epoch));
                    return true;
                }
            }
        }
        self.sparse.insert(entity)
    }

    pub(crate) fn contains(&self, entity: Entity) -> bool {
        self.slots
            .get(entity.index_u32() as usize)
            .and_then(|slot| *slot)
            .is_some_and(|(stored, epoch)| stored == entity && epoch == self.epoch)
            || self.sparse.contains(&entity)
    }

    pub(crate) fn clear(&mut self) {
        self.sparse.clear();
        self.epoch = self.epoch.wrapping_add(1);
        if self.epoch == 0 {
            self.slots.fill(None);
            self.epoch = 1;
        }
    }
}

#[cfg(test)]
mod wave_tests {
    use super::EntityWaveSet;
    use bevy_ecs::{entity::Entity, world::World};

    #[test]
    fn deduplicates_recycled_and_sparse_entities_across_waves() {
        let mut world = World::new();
        let old = world.spawn_empty().id();
        let new =
            Entity::from_index_and_generation(old.index(), old.generation().after_versions(1));
        let sparse = Entity::from_raw_u32(20_000_000).unwrap();
        let mut set = EntityWaveSet::default();
        for entity in [old, new, sparse] {
            assert!(set.insert(entity));
            assert!(!set.insert(entity));
        }
        set.clear();
        for entity in [new, old, sparse] {
            assert!(set.insert(entity));
            assert!(!set.insert(entity));
        }
    }
}

/// Deduplicated queue of plans requiring orchestration work.
#[derive(Debug, Clone, Default, Resource)]
pub struct PlanWorkQueue {
    dirty: EntityWaveSet,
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
    dirty: EntityWaveSet,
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
