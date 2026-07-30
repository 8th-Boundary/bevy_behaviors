#![cfg(feature = "derive")]

use std::any::TypeId;

use bevy_app::{App, Update};
use bevy_behaviors::prelude::*;
use bevy_ecs::message::Messages;
use bevy_ecs::prelude::*;
use bevy_ecs::system::Command;

#[cfg(feature = "semantics")]
use bevy_behaviors::__bevy_semantics::{SemanticComponents, SemanticType as _, Semantics};

#[derive(Component, Clone, Debug, PartialEq, Behavior)]
#[behavior_policy = "state_based"]
#[semantic(kind = "StatefulBehavior")]
struct StatefulBehavior {
    value: u32,
    label: String,
    samples: Vec<u16>,
    #[behavior_state]
    state: BehaviorState,
}

impl StatefulBehavior {
    fn new(value: u32) -> Self {
        Self {
            value,
            label: "stateful".to_string(),
            samples: vec![2, 4, 8],
            state: BehaviorState::Inactive,
        }
    }
}

#[derive(Component, Clone, Debug, PartialEq, Behavior)]
#[behavior_policy = "composition_based"]
#[semantic(kind = "EphemeralBehavior")]
struct EphemeralBehavior {
    value: u64,
    #[behavior_state]
    state: BehaviorState,
}

impl EphemeralBehavior {
    fn new(value: u64) -> Self {
        Self {
            value,
            state: BehaviorState::Inactive,
        }
    }
}

#[derive(Component, Clone, Debug)]
struct BrokenBehavior {
    state: BehaviorState,
}

impl Behavior for BrokenBehavior {
    const POLICY: BehaviorPolicy = BehaviorPolicy::StateBased;
    const ALIGN: usize = 1;

    fn encode_len(&self) -> usize {
        1
    }

    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        self.state.encode(out)
    }

    fn decode(_bytes: &[u8]) -> Result<Self, BehaviorError> {
        Err(BehaviorError::InvalidCodecValue {
            type_name: "BrokenBehavior",
            value: 99,
        })
    }

    fn state(&self) -> BehaviorState {
        self.state
    }

    fn set_state(&mut self, state: BehaviorState) {
        self.state = state;
    }
}

#[cfg(feature = "semantics")]
impl bevy_behaviors::__bevy_semantics::SemanticType for BrokenBehavior {
    const KIND: bevy_behaviors::__bevy_semantics::Kind =
        bevy_behaviors::__bevy_semantics::kind!("BrokenBehavior");
    const KIND_NAME: &'static str = "BrokenBehavior";
}

#[cfg(feature = "semantics")]
impl bevy_behaviors::__bevy_semantics::SemanticComponent for BrokenBehavior {}

#[cfg(feature = "semantics")]
#[derive(Component, Clone, Debug, PartialEq, Behavior)]
#[behavior_policy = "state_based"]
#[semantic(kind = "ConflictingBehavior")]
struct FirstConflictingBehavior {
    #[behavior_state]
    state: BehaviorState,
}

#[cfg(feature = "semantics")]
#[derive(Component, Clone, Debug, PartialEq, Behavior)]
#[behavior_policy = "state_based"]
#[semantic(kind = "ConflictingBehavior")]
struct SecondConflictingBehavior {
    #[behavior_state]
    state: BehaviorState,
}

#[cfg(feature = "semantics")]
#[derive(
    Component,
    Clone,
    Debug,
    PartialEq,
    Behavior,
    bevy_behaviors::__bevy_semantics::SemanticComponent,
)]
#[semantic(kind = "ExplicitSemanticBehavior", standalone)]
struct ExplicitSemanticBehavior {
    #[behavior_state]
    state: BehaviorState,
}

fn finish_stateful(
    mut commands: Commands<'_, '_>,
    mut behaviors: Query<'_, '_, (Entity, &mut StatefulBehavior)>,
) {
    for (entity, mut behavior) in &mut behaviors {
        if behavior.state == BehaviorState::Start {
            behavior.state = BehaviorState::Success;
            commands.queue(BehaviorTransitionBatch::from(BehaviorTransition::new(
                entity,
                TypeId::of::<StatefulBehavior>(),
                BehaviorState::Start,
                BehaviorState::Success,
            )));
        }
    }
}

fn finish_ephemeral(
    mut commands: Commands<'_, '_>,
    mut behaviors: Query<'_, '_, (Entity, &mut EphemeralBehavior)>,
) {
    for (entity, mut behavior) in &mut behaviors {
        if behavior.state == BehaviorState::Start {
            behavior.state = BehaviorState::Success;
            commands.queue(BehaviorTransitionBatch::from(BehaviorTransition::new(
                entity,
                TypeId::of::<EphemeralBehavior>(),
                BehaviorState::Start,
                BehaviorState::Success,
            )));
        }
    }
}

fn finish_stateful_and_request_cancellation(
    mut commands: Commands<'_, '_>,
    mut cancellations: MessageWriter<'_, PlanCancellation>,
    mut behaviors: Query<'_, '_, (Entity, &mut StatefulBehavior)>,
) {
    for (entity, mut behavior) in &mut behaviors {
        if behavior.state == BehaviorState::Start {
            behavior.state = BehaviorState::Success;
            commands.queue(BehaviorTransitionBatch::from(BehaviorTransition::new(
                entity,
                TypeId::of::<StatefulBehavior>(),
                BehaviorState::Start,
                BehaviorState::Success,
            )));
            cancellations.write(PlanCancellation::new(entity));
        }
    }
}

#[cfg(feature = "semantics")]
fn single_behavior_plan<T>(behavior: &T) -> Plan
where
    T: Behavior + bevy_behaviors::__bevy_semantics::SemanticComponent,
{
    let mut builder = PlanBuilder::new();
    builder.begin_phase().unwrap();
    builder.push_behavior(behavior).unwrap();
    builder.end_phase().unwrap();
    builder.build().unwrap()
}

#[cfg(not(feature = "semantics"))]
fn single_behavior_plan<T: Behavior>(behavior: &T) -> Plan {
    let mut builder = PlanBuilder::new();
    builder.begin_phase().unwrap();
    builder.push_behavior(behavior).unwrap();
    builder.end_phase().unwrap();
    builder.build().unwrap()
}

#[test]
fn derived_codec_round_trips_and_rejects_truncated_data() {
    let behavior = StatefulBehavior::new(42);
    let mut bytes = vec![0; behavior.encode_len()];
    behavior.encode(&mut bytes).unwrap();

    assert_eq!(StatefulBehavior::decode(&bytes).unwrap(), behavior);

    let error = StatefulBehavior::decode(&bytes[..bytes.len() - 1]).unwrap_err();
    assert!(matches!(error, BehaviorError::CodecBufferTooSmall { .. }));
}

#[cfg(feature = "stable_id")]
#[test]
fn stable_id_codec_round_trips_without_runtime_entity_data() {
    let id = bevy_stable_id::StableId::derive(bevy_stable_id::StableId::NIL, b"behavior/target");
    let mut bytes = vec![0; id.encode_len()];
    id.encode(&mut bytes).unwrap();

    let mut cursor = 0;
    assert_eq!(
        bevy_stable_id::StableId::decode(&bytes, &mut cursor).unwrap(),
        id
    );
    assert_eq!(cursor, core::mem::size_of::<u128>());
}

#[test]
fn builder_rejects_duplicate_behavior_types_without_corrupting_the_phase() {
    let mut builder = PlanBuilder::new();
    builder.begin_phase().unwrap();
    builder.push_behavior(&StatefulBehavior::new(1)).unwrap();

    let error = match builder.push_behavior(&StatefulBehavior::new(2)) {
        Ok(_) => panic!("duplicate behavior type was accepted"),
        Err(error) => error,
    };
    assert!(matches!(
        error,
        BehaviorError::DuplicateBehaviorTypeInPhase { .. }
    ));

    builder.end_phase().unwrap();
    let plan = builder.build().unwrap();
    assert_eq!(plan.phase_count(), 1);
    assert_eq!(plan.phase_behavior_count(0), 1);
}

#[cfg(feature = "semantics")]
#[test]
fn behaviors_plugin_seeds_the_behavior_schema() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin);

    let semantics = app.world().resource::<Semantics>();
    for (name, kind) in BEHAVIOR_SEMANTIC_KINDS {
        assert_eq!(semantics.kind(*name), Ok(*kind));
    }
    assert!(semantics.is_a(STATE_BASED_POLICY, BEHAVIOR_POLICY));
    assert!(semantics.is_a(COMPOSITION_BASED_POLICY, BEHAVIOR_POLICY));
    assert!(semantics.is_a(
        USES_POLICY,
        bevy_behaviors::__bevy_semantics::core::RELATION
    ));
    assert_eq!(policy_kind(BehaviorPolicy::StateBased), STATE_BASED_POLICY);
    assert_eq!(
        policy_kind(BehaviorPolicy::CompositionBased),
        COMPOSITION_BASED_POLICY
    );
}

#[cfg(feature = "semantics")]
#[test]
fn behaviors_plugin_reuses_an_existing_semantics_plugin() {
    let mut app = App::new();
    app.add_plugins(bevy_behaviors::__bevy_semantics::SemanticsPlugin)
        .add_plugins(BehaviorsPlugin);

    assert_eq!(
        app.world()
            .resource::<Semantics>()
            .kind("bevy_behaviors::policy"),
        Ok(BEHAVIOR_POLICY)
    );
}

#[cfg(feature = "semantics")]
#[test]
fn plan_entries_keep_type_and_kind_and_first_entry_registers_the_component() {
    let plan = single_behavior_plan(&StatefulBehavior::new(21));
    let entry = plan.behavior(0).expect("one behavior entry");
    assert_eq!(entry.type_id, TypeId::of::<StatefulBehavior>());
    assert_eq!(entry.kind, StatefulBehavior::KIND);

    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin);
    let entity = app.world_mut().spawn(plan).id();
    assert!(app.world().resource::<SemanticComponents>().is_empty());

    app.update();

    let component_id = app
        .world()
        .component_id::<StatefulBehavior>()
        .expect("behavior component should be registered");
    let mappings = app.world().resource::<SemanticComponents>();
    assert_eq!(
        mappings.component_id(StatefulBehavior::KIND),
        Some(component_id)
    );
    assert_eq!(mappings.kind(component_id), Some(StatefulBehavior::KIND));
    assert!(app.world().entity(entity).contains::<StatefulBehavior>());
    assert_eq!(
        app.world()
            .resource::<Semantics>()
            .kind_of::<StatefulBehavior>(),
        Ok(StatefulBehavior::KIND)
    );
    let semantics = app.world().resource::<Semantics>();
    assert!(semantics.is_a(StatefulBehavior::KIND, BEHAVIOR));
    assert!(semantics.has_edge(StatefulBehavior::KIND, USES_POLICY, STATE_BASED_POLICY));
}

#[cfg(feature = "semantics")]
#[test]
fn explicit_semantic_prewarming_is_idempotent_with_runtime_entry() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_semantic_behavior::<StatefulBehavior>();
    let before = app.world().resource::<SemanticComponents>().len();
    app.world_mut()
        .spawn(single_behavior_plan(&StatefulBehavior::new(34)));

    app.update();

    assert_eq!(app.world().resource::<SemanticComponents>().len(), before);
}

#[cfg(feature = "semantics")]
#[test]
fn behavior_registration_repairs_removed_schema_and_type_edges() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_semantic_behavior::<StatefulBehavior>();

    assert!(app
        .world_mut()
        .resource_mut::<Semantics>()
        .unregister_kind(BEHAVIOR)
        .unwrap());
    assert!(!app
        .world()
        .resource::<Semantics>()
        .is_a(StatefulBehavior::KIND, BEHAVIOR));

    app.world_mut()
        .try_register_semantic_behavior::<StatefulBehavior>()
        .unwrap();

    let semantics = app.world().resource::<Semantics>();
    assert_eq!(semantics.kind("bevy_behaviors::behavior"), Ok(BEHAVIOR));
    assert!(semantics.is_a(StatefulBehavior::KIND, BEHAVIOR));
}

#[cfg(feature = "semantics")]
#[test]
fn explicit_semantic_component_derive_does_not_conflict_with_behavior_derive() {
    let plan = single_behavior_plan(&ExplicitSemanticBehavior {
        state: BehaviorState::Inactive,
    });
    assert_eq!(
        plan.behavior(0).unwrap().kind,
        ExplicitSemanticBehavior::KIND
    );
}

#[cfg(feature = "semantics")]
#[test]
fn behavior_component_ids_are_independent_between_worlds() {
    #[derive(Component)]
    struct Perturbation;

    let plan = single_behavior_plan(&StatefulBehavior::new(55));
    let mut first = App::new();
    first.add_plugins(BehaviorsPlugin);
    first.world_mut().spawn(plan.clone());

    let mut second = App::new();
    second.world_mut().register_component::<Perturbation>();
    second.add_plugins(BehaviorsPlugin);
    second.world_mut().spawn(plan);

    first.update();
    second.update();

    let first_id = first
        .world()
        .component_id::<StatefulBehavior>()
        .expect("first component ID");
    let second_id = second
        .world()
        .component_id::<StatefulBehavior>()
        .expect("second component ID");
    assert_ne!(first_id, second_id);
    assert_eq!(
        first
            .world()
            .resource::<SemanticComponents>()
            .kind(first_id),
        Some(StatefulBehavior::KIND)
    );
    assert_eq!(
        second
            .world()
            .resource::<SemanticComponents>()
            .kind(second_id),
        Some(StatefulBehavior::KIND)
    );
}

#[cfg(feature = "semantics")]
#[test]
fn semantic_registration_error_uses_plan_error_and_exact_unwind() {
    let mut builder = PlanBuilder::new();
    builder.begin_phase().unwrap();
    builder
        .push_behavior(&FirstConflictingBehavior {
            state: BehaviorState::Inactive,
        })
        .unwrap();
    builder
        .push_behavior(&SecondConflictingBehavior {
            state: BehaviorState::Inactive,
        })
        .unwrap();
    builder.end_phase().unwrap();

    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin);
    let entity = app
        .world_mut()
        .spawn((
            builder.build().unwrap(),
            SecondConflictingBehavior {
                state: BehaviorState::Running,
            },
        ))
        .id();

    app.update();

    let entity_ref = app.world().entity(entity);
    assert_eq!(entity_ref.get::<Plan>().unwrap().state(), PlanState::Error);
    assert_eq!(
        entity_ref.get::<FirstConflictingBehavior>().unwrap().state,
        BehaviorState::Inactive
    );
    assert_eq!(
        entity_ref.get::<SecondConflictingBehavior>().unwrap().state,
        BehaviorState::Running,
        "a behavior that never entered must not be unwound"
    );

    let errors = app
        .world_mut()
        .resource_mut::<PlanErrorQueue>()
        .drain()
        .collect::<Vec<_>>();
    assert!(matches!(
        errors.as_slice(),
        [PlanError {
            error: BehaviorError::SemanticRegistration {
                source: bevy_behaviors::__bevy_semantics::SemanticError::KindComponentConflict { .. },
                ..
            },
            ..
        }]
    ));
}

#[test]
fn state_based_behavior_completes_and_remains_inactive() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .add_systems(Update, finish_stateful);

    let entity = app
        .world_mut()
        .spawn(single_behavior_plan(&StatefulBehavior::new(7)))
        .id();

    app.update();

    let entity_ref = app.world().entity(entity);
    let plan = entity_ref.get::<Plan>().unwrap();
    let behavior = entity_ref.get::<StatefulBehavior>().unwrap();
    assert_eq!(plan.state(), PlanState::Success);
    assert_eq!(plan.progress().success, 1);
    assert_eq!(behavior.state, BehaviorState::Inactive);
}

#[test]
fn composition_based_behavior_is_removed_after_phase_exit() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .add_systems(Update, finish_ephemeral);

    let entity = app
        .world_mut()
        .spawn(single_behavior_plan(&EphemeralBehavior::new(11)))
        .id();

    app.update();

    let entity_ref = app.world().entity(entity);
    assert_eq!(
        entity_ref.get::<Plan>().unwrap().state(),
        PlanState::Success
    );
    assert!(!entity_ref.contains::<EphemeralBehavior>());

    #[cfg(feature = "semantics")]
    assert!(app.world().resource::<Semantics>().has_edge(
        EphemeralBehavior::KIND,
        USES_POLICY,
        COMPOSITION_BASED_POLICY
    ));
}

#[test]
fn active_plan_cannot_be_reset() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin);
    let entity = app
        .world_mut()
        .spawn(single_behavior_plan(&StatefulBehavior::new(5)))
        .id();

    app.update();

    let error = app
        .world_mut()
        .entity_mut(entity)
        .get_mut::<Plan>()
        .unwrap()
        .reset_runtime()
        .unwrap_err();
    assert_eq!(error, BehaviorError::CannotResetActivePlan);
}

#[test]
fn cloning_a_running_plan_creates_a_fresh_runtime_instance() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin);
    let entity = app
        .world_mut()
        .spawn(single_behavior_plan(&StatefulBehavior::new(5)))
        .id();

    app.update();

    let clone = app.world().entity(entity).get::<Plan>().unwrap().clone();
    assert_eq!(clone.state(), PlanState::Inactive);
    assert_eq!(clone.current(), &PhaseState::default());
    assert_eq!(clone.progress(), &PhaseProgress::default());
    assert_eq!(clone.phase_count(), 1);
    assert_eq!(clone.run_id(), None);
}

#[test]
fn activation_failure_marks_the_plan_and_is_reported() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin);
    let mut outcome_reader = app
        .world()
        .resource::<Messages<PlanOutcome>>()
        .get_cursor_current();
    let entity = app
        .world_mut()
        .spawn(single_behavior_plan(&BrokenBehavior {
            state: BehaviorState::Inactive,
        }))
        .id();

    app.update();

    assert_eq!(
        app.world().entity(entity).get::<Plan>().unwrap().state(),
        PlanState::Error
    );

    let errors = app
        .world_mut()
        .resource_mut::<PlanErrorQueue>()
        .drain()
        .collect::<Vec<_>>();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].entity, entity);
    assert!(matches!(
        errors[0].error,
        BehaviorError::InvalidCodecValue {
            type_name: "BrokenBehavior",
            value: 99,
        }
    ));

    let outcomes = outcome_reader
        .read(app.world().resource::<Messages<PlanOutcome>>())
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].entity, entity);
    assert_eq!(outcomes[0].state, PlanState::Error);
    assert_eq!(
        Some(outcomes[0].run_id),
        app.world().entity(entity).get::<Plan>().unwrap().run_id()
    );

    #[cfg(feature = "semantics")]
    {
        let component_id = app
            .world()
            .component_id::<BrokenBehavior>()
            .expect("manual behavior component should register before decoding");
        assert_eq!(
            app.world()
                .resource::<SemanticComponents>()
                .kind(component_id),
            Some(BrokenBehavior::KIND)
        );
    }
}

#[test]
fn phases_advance_in_order_across_updates() {
    let mut builder = PlanBuilder::new();
    builder.begin_phase().unwrap();
    builder.push_behavior(&StatefulBehavior::new(1)).unwrap();
    builder.end_phase().unwrap();
    builder.begin_phase().unwrap();
    builder.push_behavior(&StatefulBehavior::new(2)).unwrap();
    builder.end_phase().unwrap();

    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .add_systems(Update, finish_stateful);
    let entity = app.world_mut().spawn(builder.build().unwrap()).id();

    app.update();

    let entity_ref = app.world().entity(entity);
    let plan = entity_ref.get::<Plan>().unwrap();
    let behavior = entity_ref.get::<StatefulBehavior>().unwrap();
    assert_eq!(plan.state(), PlanState::Running);
    assert_eq!(plan.current().index, 1);
    assert_eq!(behavior.value, 2);
    assert_eq!(behavior.state, BehaviorState::Start);

    app.update();

    let entity_ref = app.world().entity(entity);
    assert_eq!(
        entity_ref.get::<Plan>().unwrap().state(),
        PlanState::Success
    );
    assert_eq!(
        entity_ref.get::<StatefulBehavior>().unwrap().state,
        BehaviorState::Inactive
    );
}

#[test]
fn terminal_transition_from_running_completes_active_slot() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin);
    let entity = app
        .world_mut()
        .spawn(single_behavior_plan(&EphemeralBehavior::new(13)))
        .id();

    app.update();
    assert!(app.world().entity(entity).contains::<EphemeralBehavior>());

    Command::apply(
        BehaviorTransitionBatch::from(BehaviorTransition::new(
            entity,
            TypeId::of::<EphemeralBehavior>(),
            BehaviorState::Running,
            BehaviorState::Success,
        )),
        app.world_mut(),
    );

    app.update();

    let entity_ref = app.world().entity(entity);
    assert_eq!(
        entity_ref.get::<Plan>().unwrap().state(),
        PlanState::Success
    );
    assert!(!entity_ref.contains::<EphemeralBehavior>());
}

#[test]
fn invalid_transition_fails_and_cleans_up_the_active_phase() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin);
    let entity = app
        .world_mut()
        .spawn(single_behavior_plan(&EphemeralBehavior::new(13)))
        .id();

    app.update();
    assert!(app.world().entity(entity).contains::<EphemeralBehavior>());

    Command::apply(
        BehaviorTransitionBatch::from(BehaviorTransition::new(
            entity,
            TypeId::of::<EphemeralBehavior>(),
            BehaviorState::Inactive,
            BehaviorState::Success,
        )),
        app.world_mut(),
    );

    let entity_ref = app.world().entity(entity);
    assert_eq!(entity_ref.get::<Plan>().unwrap().state(), PlanState::Error);
    assert!(!entity_ref.contains::<EphemeralBehavior>());

    let errors = app
        .world_mut()
        .resource_mut::<PlanErrorQueue>()
        .drain()
        .collect::<Vec<_>>();
    assert!(matches!(
        errors.as_slice(),
        [PlanError {
            error: BehaviorError::BehaviorTransitionSourceMismatch { .. },
            ..
        }]
    ));
}

#[test]
fn cancellation_exits_active_behaviors_and_broadcasts_to_independent_readers() {
    let mut builder = PlanBuilder::new();
    builder.begin_phase().unwrap();
    builder.push_behavior(&StatefulBehavior::new(7)).unwrap();
    builder.push_behavior(&EphemeralBehavior::new(11)).unwrap();
    builder.end_phase().unwrap();

    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin);
    let entity = app.world_mut().spawn(builder.build().unwrap()).id();

    app.update();

    let run_id = app
        .world()
        .entity(entity)
        .get::<Plan>()
        .unwrap()
        .run_id()
        .expect("activated plan must have a run ID");
    let mut first_reader = app
        .world()
        .resource::<Messages<PlanOutcome>>()
        .get_cursor_current();
    let mut second_reader = first_reader.clone();

    app.world_mut()
        .write_message(PlanCancellation::for_run(entity, run_id));
    app.update();

    let entity_ref = app.world().entity(entity);
    let plan = entity_ref.get::<Plan>().unwrap();
    assert_eq!(plan.state(), PlanState::Cancelled);
    assert_eq!(plan.progress().cancelled, 2);
    assert_eq!(
        entity_ref.get::<StatefulBehavior>().unwrap().state,
        BehaviorState::Inactive
    );
    assert!(!entity_ref.contains::<EphemeralBehavior>());

    let messages = app.world().resource::<Messages<PlanOutcome>>();
    let expected = PlanOutcome {
        entity,
        run_id,
        state: PlanState::Cancelled,
    };
    assert_eq!(
        first_reader.read(messages).copied().collect::<Vec<_>>(),
        vec![expected]
    );
    assert_eq!(
        second_reader.read(messages).copied().collect::<Vec<_>>(),
        vec![expected]
    );

    app.world_mut()
        .resource_mut::<PlanWorkQueue>()
        .enqueue(entity);
    app.update();
    assert!(first_reader
        .read(app.world().resource::<Messages<PlanOutcome>>())
        .next()
        .is_none());
}

#[test]
fn targeted_cancellation_does_not_cancel_a_replacement_run() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin);
    let entity = app
        .world_mut()
        .spawn(single_behavior_plan(&StatefulBehavior::new(5)))
        .id();

    app.update();
    let first_run = app
        .world()
        .entity(entity)
        .get::<Plan>()
        .unwrap()
        .run_id()
        .unwrap();

    app.world_mut()
        .write_message(PlanCancellation::for_run(entity, first_run));
    app.update();

    app.world_mut()
        .entity_mut(entity)
        .get_mut::<Plan>()
        .unwrap()
        .reset_runtime()
        .unwrap();
    app.world_mut()
        .resource_mut::<PlanWorkQueue>()
        .enqueue(entity);
    app.update();

    let second_run = app
        .world()
        .entity(entity)
        .get::<Plan>()
        .unwrap()
        .run_id()
        .unwrap();
    assert_ne!(first_run, second_run);

    app.world_mut()
        .write_message(PlanCancellation::for_run(entity, first_run));
    app.update();
    assert_eq!(
        app.world().entity(entity).get::<Plan>().unwrap().state(),
        PlanState::Running
    );

    app.world_mut()
        .write_message(PlanCancellation::for_run(entity, second_run));
    app.update();
    assert_eq!(
        app.world().entity(entity).get::<Plan>().unwrap().state(),
        PlanState::Cancelled
    );
}

#[test]
fn completed_phase_wins_over_same_frame_cancellation() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .add_systems(Update, finish_stateful_and_request_cancellation);
    let mut outcome_reader = app
        .world()
        .resource::<Messages<PlanOutcome>>()
        .get_cursor_current();
    let entity = app
        .world_mut()
        .spawn(single_behavior_plan(&StatefulBehavior::new(9)))
        .id();

    app.update();

    assert_eq!(
        app.world().entity(entity).get::<Plan>().unwrap().state(),
        PlanState::Success
    );
    let outcomes = outcome_reader
        .read(app.world().resource::<Messages<PlanOutcome>>())
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].state, PlanState::Success);
}

#[test]
fn reported_behavior_error_is_diagnosed_and_keeps_precedence_over_cancellation() {
    let mut builder = PlanBuilder::new();
    builder.begin_phase().unwrap();
    builder.push_behavior(&StatefulBehavior::new(7)).unwrap();
    builder.push_behavior(&EphemeralBehavior::new(11)).unwrap();
    builder.end_phase().unwrap();

    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin);
    let entity = app.world_mut().spawn(builder.build().unwrap()).id();
    app.update();

    let run_id = app
        .world()
        .entity(entity)
        .get::<Plan>()
        .unwrap()
        .run_id()
        .unwrap();
    Command::apply(
        BehaviorTransitionBatch::from(BehaviorTransition::new(
            entity,
            TypeId::of::<StatefulBehavior>(),
            BehaviorState::Start,
            BehaviorState::Error,
        )),
        app.world_mut(),
    );
    app.world_mut()
        .write_message(PlanCancellation::for_run(entity, run_id));
    app.update();

    let entity_ref = app.world().entity(entity);
    let plan = entity_ref.get::<Plan>().unwrap();
    assert_eq!(plan.state(), PlanState::Error);
    assert_eq!(plan.progress().error, 1);
    assert_eq!(plan.progress().cancelled, 0);
    assert_eq!(
        entity_ref.get::<StatefulBehavior>().unwrap().state,
        BehaviorState::Inactive
    );
    assert!(!entity_ref.contains::<EphemeralBehavior>());

    let errors = app
        .world_mut()
        .resource_mut::<PlanErrorQueue>()
        .drain()
        .collect::<Vec<_>>();
    assert!(matches!(
        errors.as_slice(),
        [PlanError {
            error: BehaviorError::BehaviorReportedError { .. },
            ..
        }]
    ));
}

#[test]
fn expected_failure_is_broadcast_without_entering_the_error_queue() {
    let mut builder = PlanBuilder::new();
    builder.begin_phase().unwrap();
    builder.push_behavior(&StatefulBehavior::new(7)).unwrap();
    builder.push_behavior(&EphemeralBehavior::new(11)).unwrap();
    builder.end_phase().unwrap();

    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin);
    let mut outcome_reader = app
        .world()
        .resource::<Messages<PlanOutcome>>()
        .get_cursor_current();
    let entity = app.world_mut().spawn(builder.build().unwrap()).id();
    app.update();

    let run_id = app
        .world()
        .entity(entity)
        .get::<Plan>()
        .unwrap()
        .run_id()
        .unwrap();
    Command::apply(
        BehaviorTransitionBatch::from(BehaviorTransition::new(
            entity,
            TypeId::of::<StatefulBehavior>(),
            BehaviorState::Start,
            BehaviorState::Failure,
        )),
        app.world_mut(),
    );
    assert_eq!(
        app.world()
            .entity(entity)
            .get::<Plan>()
            .unwrap()
            .current()
            .status,
        PhaseStatus::Failure,
        "expected failure should terminate a concurrent phase immediately"
    );
    app.world_mut()
        .write_message(PlanCancellation::for_run(entity, run_id));
    app.update();

    let plan = app.world().entity(entity).get::<Plan>().unwrap();
    assert_eq!(plan.state(), PlanState::Failure);
    assert_eq!(plan.current().status, PhaseStatus::Failure);
    assert_eq!(plan.progress().failure, 1);
    assert_eq!(plan.progress().cancelled, 1);
    assert!(
        app.world().resource::<PlanErrorQueue>().is_empty(),
        "expected gameplay failure must not be diagnosed as a runtime error"
    );

    let outcomes = outcome_reader
        .read(app.world().resource::<Messages<PlanOutcome>>())
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(
        outcomes,
        vec![PlanOutcome {
            entity,
            run_id,
            state: PlanState::Failure,
        }]
    );
}

#[test]
fn reset_plan_receives_a_new_run_id() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .add_systems(Update, finish_stateful);
    let entity = app
        .world_mut()
        .spawn(single_behavior_plan(&StatefulBehavior::new(3)))
        .id();

    app.update();
    let first_run = app
        .world()
        .entity(entity)
        .get::<Plan>()
        .unwrap()
        .run_id()
        .unwrap();

    app.world_mut()
        .entity_mut(entity)
        .get_mut::<Plan>()
        .unwrap()
        .reset_runtime()
        .unwrap();
    app.world_mut()
        .resource_mut::<PlanWorkQueue>()
        .enqueue(entity);
    app.update();

    let second_run = app
        .world()
        .entity(entity)
        .get::<Plan>()
        .unwrap()
        .run_id()
        .unwrap();
    assert_ne!(first_run, second_run);
}

#[test]
fn plan_fragments_compose_as_aligned_separate_phases() {
    let mut first = PlanFragmentBuilder::new();
    first.begin_phase().unwrap();
    first
        .push_behavior(&StatefulBehavior::new(17))
        .unwrap()
        .end_phase()
        .unwrap();

    let mut second = PlanFragmentBuilder::new();
    second.begin_phase().unwrap();
    second
        .push_behavior(&EphemeralBehavior::new(29))
        .unwrap()
        .end_phase()
        .unwrap();

    let first = first.build().unwrap();
    let second = second.build().unwrap();
    let mut builder = PlanBuilder::new();
    builder.push_fragment(&first).unwrap();
    builder.push_fragment(&second).unwrap();
    let plan = builder.build().unwrap();

    assert_eq!(plan.phases().len(), 2);
    assert_eq!(plan.behaviors().len(), 2);
    assert_eq!(
        StatefulBehavior::decode(plan.behavior_bytes(0).unwrap()).unwrap(),
        StatefulBehavior::new(17)
    );
    assert_eq!(
        EphemeralBehavior::decode(plan.behavior_bytes(1).unwrap()).unwrap(),
        EphemeralBehavior::new(29)
    );
}
