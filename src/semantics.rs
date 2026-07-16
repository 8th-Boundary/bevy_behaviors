//! Semantic schema and registration helpers for behavior types.

use bevy_app::App;
use bevy_ecs::component::ComponentId;
use bevy_ecs::prelude::World;
use bevy_semantics::core::{IS_A, RELATION};
use bevy_semantics::{
    cartesian_edges, semantic_kinds, SemanticComponent, SemanticError, SemanticWorldExt, Semantics,
};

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
