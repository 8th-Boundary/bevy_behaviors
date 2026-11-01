use bevy_ecs::component::{Component, Mutable};
use bevy_ecs::entity::Entity;
use bevy_ecs::prelude::World;

use crate::error::BehaviorError;
use crate::state::{BehaviorPolicy, BehaviorState};

/// A component that can be baked into and activated by a [`crate::Plan`].
pub trait Behavior: Component<Mutability = Mutable> + Send + Sync + 'static {
    /// Whether phase exit deactivates or removes this component.
    const POLICY: BehaviorPolicy;

    /// Required alignment of the encoded behavior payload.
    const ALIGN: usize;

    /// Number of bytes required by [`Behavior::encode`].
    fn encode_len(&self) -> usize;

    /// Encode this behavior into an exactly-sized output buffer.
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError>;

    /// Decode a behavior from bytes previously produced by [`Behavior::encode`].
    fn decode(bytes: &[u8]) -> Result<Self, BehaviorError>
    where
        Self: Sized;

    /// Reset an existing component from its baked payload.
    ///
    /// Implementations may reuse owned allocations. On error they must leave
    /// the existing component unchanged. The default decodes and replaces it.
    fn decode_into(&mut self, bytes: &[u8]) -> Result<(), BehaviorError>
    where
        Self: Sized,
    {
        *self = Self::decode(bytes)?;
        Ok(())
    }

    /// Return the component's authoritative lifecycle state.
    fn state(&self) -> BehaviorState;

    /// Replace the component's authoritative lifecycle state.
    fn set_state(&mut self, state: BehaviorState);
}

#[cfg(feature = "semantics")]
pub(crate) trait RuntimeBehavior: Behavior + bevy_semantics::SemanticComponent {}

#[cfg(feature = "semantics")]
impl<T> RuntimeBehavior for T where T: Behavior + bevy_semantics::SemanticComponent {}

#[cfg(not(feature = "semantics"))]
pub(crate) trait RuntimeBehavior: Behavior {}

#[cfg(not(feature = "semantics"))]
impl<T> RuntimeBehavior for T where T: Behavior {}

#[derive(Clone, Copy)]
pub(crate) struct BehaviorRuntimeInfo {
    pub enter: fn(&mut World, Entity, &[u8], BehaviorState) -> Result<(), BehaviorError>,
    pub exit: fn(&mut World, Entity),
    pub state_based: bool,
}

impl BehaviorRuntimeInfo {
    #[inline]
    pub fn of<T>() -> Self
    where
        T: RuntimeBehavior,
    {
        Self {
            enter: enter_behavior::<T>,
            exit: exit_behavior::<T>,
            state_based: T::POLICY == BehaviorPolicy::StateBased,
        }
    }
}

#[inline]
pub(crate) fn enter_behavior<T>(
    world: &mut World,
    entity: Entity,
    bytes: &[u8],
    state: BehaviorState,
) -> Result<(), BehaviorError>
where
    T: RuntimeBehavior,
{
    if world.get_entity(entity).is_err() {
        return Ok(());
    }

    #[cfg(feature = "semantics")]
    crate::BehaviorSemanticWorldExt::try_register_semantic_behavior::<T>(world).map_err(
        |source| BehaviorError::SemanticRegistration {
            type_name: core::any::type_name::<T>(),
            source,
        },
    )?;

    let entity_id = entity;
    let Ok(mut entity) = world.get_entity_mut(entity_id) else {
        return Ok(());
    };
    if let Some(mut existing) = entity.get_mut::<T>() {
        existing.decode_into(bytes)?;
        existing.set_state(state);
    } else {
        let mut value = T::decode(bytes)?;
        value.set_state(state);
        entity.insert(value);
    }
    if let Some(mut active) = world.get_resource_mut::<crate::ActiveBehaviors<T>>() {
        active.insert(entity_id);
    }
    Ok(())
}

/// Commit a value decoded after the lifecycle wave validated this type.
pub(crate) fn enter_prepared<T: RuntimeBehavior>(
    world: &mut World,
    entity_id: Entity,
    bytes: &[u8],
    mut value: T,
) -> Result<(), BehaviorError> {
    let Ok(mut entity) = world.get_entity_mut(entity_id) else {
        return Ok(());
    };
    if let Some(mut existing) = entity.get_mut::<T>() {
        existing.decode_into(bytes)?;
        existing.set_state(BehaviorState::Start);
    } else {
        value.set_state(BehaviorState::Start);
        entity.insert(value);
    }
    if let Some(mut active) = world.get_resource_mut::<crate::ActiveBehaviors<T>>() {
        active.insert(entity_id);
    }
    Ok(())
}

#[inline]
fn exit_behavior<T>(world: &mut World, entity: Entity)
where
    T: RuntimeBehavior,
{
    if let Some(mut active) = world.get_resource_mut::<crate::ActiveBehaviors<T>>() {
        active.remove(entity);
    }
    let Ok(mut entity) = world.get_entity_mut(entity) else {
        return;
    };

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
    T: RuntimeBehavior,
{
    BehaviorRuntimeInfo::of::<T>()
}
