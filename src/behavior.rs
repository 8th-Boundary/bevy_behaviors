use bevy_ecs::component::{Component, Mutable};
use bevy_ecs::entity::Entity;
use bevy_ecs::prelude::World;
use core::any::TypeId;

use crate::state::{BehaviorPolicy, BehaviorState};

pub trait Behavior: Component<Mutability = Mutable> + Send + Sync + 'static {
    const POLICY: BehaviorPolicy;
    const ALIGN: usize;

    fn encode_len(&self) -> usize;
    fn encode(&self, out: &mut [u8]);
    fn decode(bytes: &[u8]) -> Self
    where
        Self: Sized;

    fn state(&self) -> BehaviorState;
    fn set_state(&mut self, state: BehaviorState);
}

pub trait BehaviorDescribe {
    fn describe(&self) -> String;
}

#[derive(Clone, Copy)]
pub(crate) struct BehaviorRuntimeInfo {
    pub type_id: TypeId,
    pub enter: fn(&mut World, Entity, &[u8], BehaviorState),
    pub exit: fn(&mut World, Entity),
}

impl BehaviorRuntimeInfo {
    #[inline]
    pub fn of<T>() -> Self
    where
        T: Behavior,
    {
        Self {
            type_id: TypeId::of::<T>(),
            enter: enter_behavior::<T>,
            exit: exit_behavior::<T>,
        }
    }
}

#[inline]
fn enter_behavior<T>(
    world: &mut World,
    entity: Entity,
    bytes: &[u8],
    state: BehaviorState,
)
where
    T: Behavior,
{
    let mut entity = world.entity_mut(entity);
    let mut value = T::decode(bytes);
    value.set_state(state);
    if let Some(mut existing) = entity.get_mut::<T>() {
        *existing = value;
    } else {
        entity.insert(value);
    }
}

#[inline]
fn exit_behavior<T>(world: &mut World, entity: Entity)
where
    T: Behavior,
{
    let mut entity = world.entity_mut(entity);
    match T::POLICY {
        BehaviorPolicy::StateBased => {
            if let Some(mut value) = entity.get_mut::<T>() {
                value.set_state(BehaviorState::Inactive);
            }
        }
        BehaviorPolicy::CompositionBased => {
            entity.remove::<T>();
        }
    }
}

pub(crate) fn behavior_runtime_info<T>() -> BehaviorRuntimeInfo
where
    T: Behavior,
{
    BehaviorRuntimeInfo::of::<T>()
}
