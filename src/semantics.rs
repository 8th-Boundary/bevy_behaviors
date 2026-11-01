//! Semantic schema and registration helpers for behavior types.

use bevy_app::App;
use bevy_ecs::component::ComponentId;
use bevy_ecs::prelude::{Resource, World};
use bevy_semantics::core::{IS_A, RELATION};
use bevy_semantics::{
    cartesian_edges, semantic_kinds, SemanticComponent, SemanticComponents, SemanticError,
    SemanticSnapshot, SemanticWorldExt, Semantics,
};
use std::any::TypeId;
use std::collections::HashMap;
use std::sync::Arc;

use crate::{Behavior, BehaviorPolicy};

semantic_kinds! {
    /// Compile-time declarations for the ontology installed by `BehaviorsPlugin`.
    pub const BEHAVIOR_SEMANTIC_KINDS = {
        BEHAVIOR = "bevy_behaviors::behavior",
        BEHAVIOR_POLICY = "bevy_behaviors::policy",
        STATE_BASED_POLICY = "bevy_behaviors::policy::state_based",
        COMPOSITION_BASED_POLICY = "bevy_behaviors::policy::composition_based",
        USES_POLICY = "bevy_behaviors::uses_policy",
    };
}

const POLICY_KINDS: [bevy_semantics::Kind; 2] = [STATE_BASED_POLICY, COMPOSITION_BASED_POLICY];

// Snapshot identity changes both on registry mutation and resource replacement.
// The world-local component mapping is checked separately on every cache hit.
#[derive(Default, Resource)]
struct BehaviorSemanticCache {
    snapshot: Option<Arc<SemanticSnapshot>>,
    components: HashMap<TypeId, ComponentId>,
}

/// Fallible world-level registration for a semantic behavior component.
pub trait BehaviorSemanticWorldExt {
    /// Register `T` as a semantic component and classify it as a behavior with
    /// the policy declared by [`Behavior::POLICY`].
    fn try_register_semantic_behavior<T>(&mut self) -> Result<ComponentId, SemanticError>
    where
        T: Behavior + SemanticComponent;
}

impl BehaviorSemanticWorldExt for World {
    fn try_register_semantic_behavior<T>(&mut self) -> Result<ComponentId, SemanticError>
    where
        T: Behavior + SemanticComponent,
    {
        if let (Some(semantics), Some(mappings), Some(cache)) = (
            self.get_resource::<Semantics>(),
            self.get_resource::<SemanticComponents>(),
            self.get_resource::<BehaviorSemanticCache>(),
        ) {
            if let (Some(snapshot), Some(&component_id)) =
                (&cache.snapshot, cache.components.get(&TypeId::of::<T>()))
            {
                if mappings.component_id(T::KIND) == Some(component_id)
                    && self.component_id::<T>() == Some(component_id)
                    && Arc::ptr_eq(snapshot, &semantics.snapshot())
                {
                    return Ok(component_id);
                }
            }
        }

        // A mapping may outlive replacement of the Semantics resource. Repair
        // the registry's static binding before the component helper's fast path.
        self.try_register_component_kind::<T>(T::KIND_NAME, T::KIND)?;
        let component_id = self.try_register_semantic_component::<T>()?;
        let policy_kind = policy_kind(T::POLICY);

        let already_classified = {
            let semantics = self.resource::<Semantics>();
            semantics.has_edge(T::KIND, IS_A, BEHAVIOR)
                && semantics.has_edge(T::KIND, USES_POLICY, policy_kind)
        };
        if !already_classified {
            ensure_behavior_schema(self)?;
            self.resource_mut::<Semantics>().add_edges([
                (T::KIND, IS_A, BEHAVIOR),
                (T::KIND, USES_POLICY, policy_kind),
            ])?;
        }

        let snapshot = self.resource::<Semantics>().snapshot();
        let mut cache = self.get_resource_or_init::<BehaviorSemanticCache>();
        if !cache
            .snapshot
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, &snapshot))
        {
            cache.components.clear();
            cache.snapshot = Some(snapshot);
        }
        cache.components.insert(TypeId::of::<T>(), component_id);
        Ok(component_id)
    }
}

/// Infallible application-builder registration for semantic behaviors.
pub trait BehaviorSemanticAppExt {
    /// Pre-register a behavior's component mapping and ontology edges.
    fn register_semantic_behavior<T>(&mut self) -> &mut Self
    where
        T: Behavior + SemanticComponent;
}

impl BehaviorSemanticAppExt for App {
    fn register_semantic_behavior<T>(&mut self) -> &mut Self
    where
        T: Behavior + SemanticComponent,
    {
        self.world_mut()
            .try_register_semantic_behavior::<T>()
            .unwrap_or_else(|error| {
                panic!(
                    "failed to register semantic behavior {}: {error}",
                    core::any::type_name::<T>()
                )
            });
        self
    }
}

pub(crate) fn ensure_behavior_schema(world: &mut World) -> Result<(), SemanticError> {
    world.init_resource::<Semantics>();

    let complete = {
        let semantics = world.resource::<Semantics>();
        BEHAVIOR_SEMANTIC_KINDS
            .iter()
            .all(|(name, kind)| semantics.kind(*name) == Ok(*kind))
            && semantics.has_edge(USES_POLICY, IS_A, RELATION)
            && POLICY_KINDS
                .iter()
                .all(|policy| semantics.has_edge(*policy, IS_A, BEHAVIOR_POLICY))
    };
    if complete {
        return Ok(());
    }

    let mut policy_edges = cartesian_edges(POLICY_KINDS, IS_A, BEHAVIOR_POLICY);
    policy_edges.push((USES_POLICY, IS_A, RELATION));

    let mut semantics = world.resource_mut::<Semantics>();
    let mut batch = semantics.batch();
    batch.register_consts(BEHAVIOR_SEMANTIC_KINDS)?;
    batch.add_edges(policy_edges)?;
    Ok(())
}

#[inline]
pub const fn policy_kind(policy: BehaviorPolicy) -> bevy_semantics::Kind {
    match policy {
        BehaviorPolicy::StateBased => STATE_BASED_POLICY,
        BehaviorPolicy::CompositionBased => COMPOSITION_BASED_POLICY,
    }
}
