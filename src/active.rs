//! Optional sparse iteration over active instances of a behavior type.

use std::any::TypeId;
use std::collections::HashMap;
use std::marker::PhantomData;

use bevy_app::App;
use bevy_ecs::entity::{Entity, EntityHashMap, EntitySet};
use bevy_ecs::lifecycle::RemovedComponents;
use bevy_ecs::prelude::{Query, ResMut, Resource, World};
use bevy_ecs::schedule::IntoScheduleConfigs;

use crate::{Behavior, BehaviorsSet};

/// Entity IDs for plan-managed active instances of `T`.
///
/// Enable this with [`ActiveBehaviorAppExt::track_active_behaviors`]. Use the
/// IDs with `Query::get_mut` when only a small fraction of resident behavior
/// components are active. Always handle missing entities: they may have been
/// despawned or removed since the last cleanup. Report terminal transitions;
/// unreported external state changes require an explicit [`Self::reconcile`].
#[derive(Resource)]
pub struct ActiveBehaviors<T: Behavior> {
    entities: Vec<Entity>,
    indices: EntityHashMap<usize>,
    marker: PhantomData<fn() -> T>,
}

#[derive(Default, Resource)]
struct ActiveRegistry(HashMap<TypeId, fn(&mut World, Entity)>);

pub(crate) fn remove_terminal(world: &mut World, kind: TypeId, entity: Entity) {
    let callback = world
        .get_resource::<ActiveRegistry>()
        .and_then(|registry| registry.0.get(&kind))
        .copied();
    if let Some(callback) = callback {
        callback(world, entity);
    }
}

fn remove_terminal_for<T: Behavior>(world: &mut World, entity: Entity) {
    if !world
        .get::<T>(entity)
        .is_some_and(|component| component.state().is_active())
    {
        if let Some(mut active) = world.get_resource_mut::<ActiveBehaviors<T>>() {
            active.remove(entity);
        }
    }
}

impl<T: Behavior> Default for ActiveBehaviors<T> {
    fn default() -> Self {
        Self {
            entities: Vec::new(),
            indices: EntityHashMap::default(),
            marker: PhantomData,
        }
    }
}

impl<T: Behavior> ActiveBehaviors<T> {
    /// Iterate active entity IDs. Order is not stable.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = Entity> + '_ {
        self.entities.iter().copied()
    }

    /// A unique entity set suitable for Bevy's parallel many-entity queries.
    pub fn entity_set(&self) -> impl EntitySet<Item = &Entity> + '_ {
        self.indices.keys()
    }

    /// Remove externally changed entries using a caller-provided validity check.
    pub fn reconcile(&mut self, mut is_active: impl FnMut(Entity) -> bool) {
        let mut index = 0;
        while index < self.entities.len() {
            let entity = self.entities[index];
            if is_active(entity) {
                index += 1;
            } else {
                self.remove(entity);
            }
        }
    }

    /// Return the number of tracked entities.
    pub fn len(&self) -> usize {
        self.entities.len()
    }

    /// Return whether no entities are tracked.
    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    pub(crate) fn insert(&mut self, entity: Entity) {
        let len = self.entities.len();
        if *self.indices.entry(entity).or_insert(len) == len {
            self.entities.push(entity);
        }
    }

    pub(crate) fn remove(&mut self, entity: Entity) {
        if let Some(index) = self.indices.remove(&entity) {
            self.entities.swap_remove(index);
            if let Some(&moved) = self.entities.get(index) {
                self.indices.insert(moved, index);
            }
        }
    }
}

/// Installs sparse tracking for a behavior type.
pub trait ActiveBehaviorAppExt {
    /// Track subsequent plan activations and clean up externally removed entities.
    fn track_active_behaviors<T: Behavior>(&mut self) -> &mut Self;
}

impl ActiveBehaviorAppExt for App {
    fn track_active_behaviors<T: Behavior>(&mut self) -> &mut Self {
        let schedules = crate::plugin::behavior_schedules(self);
        if !self.world().contains_resource::<ActiveBehaviors<T>>() {
            self.init_resource::<ActiveRegistry>();
            self.world_mut()
                .resource_mut::<ActiveRegistry>()
                .0
                .insert(TypeId::of::<T>(), remove_terminal_for::<T>);
            self.init_resource::<ActiveBehaviors<T>>().add_systems(
                schedules.completion,
                prune_active::<T>.after(BehaviorsSet::Advance),
            );
        }
        self
    }
}

fn prune_active<T: Behavior>(
    mut active: ResMut<'_, ActiveBehaviors<T>>,
    mut removed: RemovedComponents<'_, '_, T>,
    query: Query<'_, '_, &T>,
) {
    for entity in removed.read() {
        if !query
            .get(entity)
            .is_ok_and(|behavior| behavior.state().is_active())
        {
            active.remove(entity);
        }
    }
}
