#![cfg(feature = "derive")]

use std::any::TypeId;

use bevy_app::{App, PostUpdate, Update};
use bevy_behaviors::prelude::*;
use bevy_ecs::message::Messages;
use bevy_ecs::prelude::*;
use bevy_ecs::schedule::ScheduleLabel;
use bevy_ecs::system::Command;

#[cfg(feature = "semantics")]
use bevy_behaviors::__bevy_semantics::{SemanticComponents, SemanticType as _, Semantics};

#[derive(Component, Clone, Debug, PartialEq, Behavior)]
#[behavior_policy = "state_based"]
#[cfg_attr(feature = "semantics", semantic(kind = "StatefulBehavior"))]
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
#[cfg_attr(feature = "semantics", semantic(kind = "EphemeralBehavior"))]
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

#[derive(Component)]
struct ReusableBehavior {
    data: Vec<u8>,
    state: BehaviorState,
}

#[derive(Component, Clone, Debug, PartialEq, Behavior)]
#[cfg_attr(feature = "semantics", semantic(kind = "DerivedReusableBehavior"))]
struct DerivedReusableBehavior {
    #[behavior_reuse]
    path: Vec<f32>,
    #[behavior_reuse]
    label: String,
    flag: bool,
    #[behavior_state]
    state: BehaviorState,
}

macro_rules! wide_behavior {
    ($name:ident, $kind:literal) => {
        #[derive(Component, Behavior)]
        #[cfg_attr(feature = "semantics", semantic(kind = $kind))]
        struct $name {
            #[behavior_state]
            state: BehaviorState,
        }
    };
}
wide_behavior!(Wide0, "Wide0");
wide_behavior!(Wide1, "Wide1");
wide_behavior!(Wide2, "Wide2");
wide_behavior!(Wide3, "Wide3");
wide_behavior!(Wide4, "Wide4");
wide_behavior!(Wide5, "Wide5");
wide_behavior!(Wide6, "Wide6");
wide_behavior!(Wide7, "Wide7");
wide_behavior!(Wide8, "Wide8");

impl Behavior for ReusableBehavior {
    const POLICY: BehaviorPolicy = BehaviorPolicy::StateBased;
    const ALIGN: usize = 1;

    fn encode_len(&self) -> usize {
        self.data.len()
    }
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError> {
        out.copy_from_slice(&self.data);
        Ok(())
    }
    fn decode(bytes: &[u8]) -> Result<Self, BehaviorError> {
        Ok(Self {
            data: bytes.to_vec(),
            state: BehaviorState::Inactive,
        })
    }
    fn decode_into(&mut self, bytes: &[u8]) -> Result<(), BehaviorError> {
        self.data.clear();
        self.data.extend_from_slice(bytes);
        Ok(())
    }
    fn state(&self) -> BehaviorState {
        self.state
    }
    fn set_state(&mut self, state: BehaviorState) {
        self.state = state;
    }
}

#[cfg(feature = "semantics")]
impl bevy_behaviors::__bevy_semantics::SemanticType for ReusableBehavior {
    const KIND: bevy_behaviors::__bevy_semantics::Kind =
        bevy_behaviors::__bevy_semantics::kind!("ReusableBehavior");
    const KIND_NAME: &'static str = "ReusableBehavior";
}

#[cfg(feature = "semantics")]
impl bevy_behaviors::__bevy_semantics::SemanticComponent for ReusableBehavior {}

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

#[derive(ScheduleLabel, Clone, Copy, Debug, Hash, PartialEq, Eq)]
struct SimulationActivation;
#[derive(ScheduleLabel, Clone, Copy, Debug, Hash, PartialEq, Eq)]
struct SimulationCompletion;

#[test]
fn behavior_lifecycle_can_use_explicit_simulation_schedules() {
    let mut app = App::new();
    app.insert_resource(BehaviorSchedules::new(
        SimulationActivation,
        SimulationCompletion,
    ))
    .add_plugins(BehaviorsPlugin)
    .register_behavior_lifecycle::<StatefulBehavior>()
    .register_behavior_transitions::<StatefulBehavior>()
    .track_active_behaviors::<StatefulBehavior>();
    let entity = app
        .world_mut()
        .spawn((
            single_behavior_plan(&StatefulBehavior::new(7)),
            StatefulBehavior::new(0),
        ))
        .id();
    app.update();
    assert_eq!(
        app.world().get::<StatefulBehavior>(entity).unwrap().state,
        BehaviorState::Inactive
    );
    app.world_mut().run_schedule(SimulationActivation);
    assert_eq!(
        app.world().get::<StatefulBehavior>(entity).unwrap().state,
        BehaviorState::Start
    );
    assert_eq!(
        app.world()
            .resource::<ActiveBehaviors<StatefulBehavior>>()
            .len(),
        1
    );
    Command::apply(
        BehaviorTransitionBatch::from(BehaviorTransition::new(
            entity,
            TypeId::of::<StatefulBehavior>(),
            BehaviorState::Start,
            BehaviorState::Success,
        )),
        app.world_mut(),
    );
    app.world_mut().run_schedule(SimulationCompletion);
    assert_eq!(
        app.world().get::<Plan>(entity).unwrap().state(),
        PlanState::Success
    );
    assert!(app
        .world()
        .resource::<ActiveBehaviors<StatefulBehavior>>()
        .is_empty());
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

#[derive(Resource, Default)]
struct TypedRequests(
    Vec<(
        Entity,
        Option<BehaviorTransitionToken>,
        BehaviorState,
        BehaviorState,
    )>,
);

#[derive(Resource, Default)]
struct ObservedBehaviorValue(Option<u32>);

fn observe_after_advance(
    behaviors: Query<&StatefulBehavior>,
    mut observed: ResMut<ObservedBehaviorValue>,
) {
    observed.0 = behaviors.iter().next().map(|behavior| behavior.value);
}

fn submit_typed_requests(
    mut requests: ResMut<TypedRequests>,
    mut writer: BehaviorTransitionWriter<StatefulBehavior>,
) {
    for (entity, token, from, to) in requests.0.drain(..) {
        if let Some(token) = token {
            writer.push_token(entity, token, from, to);
        } else {
            writer.push(entity, from, to);
        }
    }
}

#[test]
fn typed_transitions_ignore_results_from_a_previous_run() {
    check_stale_typed_transition(false);
    check_stale_typed_transition(true);
}

fn check_stale_typed_transition(unified: bool) {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_behavior_transitions::<StatefulBehavior>()
        .init_resource::<TypedRequests>()
        .add_systems(Update, submit_typed_requests);
    app.world_mut()
        .resource_mut::<UnifiedBehaviorTransitions>()
        .0 = unified;
    let entity = app
        .world_mut()
        .spawn(single_behavior_plan(&StatefulBehavior::new(1)))
        .id();
    app.update();
    let old = app
        .world()
        .get::<Plan>(entity)
        .unwrap()
        .transition_token::<StatefulBehavior>()
        .unwrap();
    app.world_mut().resource_mut::<TypedRequests>().0.push((
        entity,
        Some(old),
        BehaviorState::Start,
        BehaviorState::Success,
    ));
    app.update();
    assert_eq!(
        app.world().get::<Plan>(entity).unwrap().state(),
        PlanState::Success
    );

    app.world_mut()
        .get_mut::<Plan>(entity)
        .unwrap()
        .reset_runtime()
        .unwrap();
    app.world_mut()
        .resource_mut::<PlanWorkQueue>()
        .enqueue(entity);
    app.update();
    let current = app
        .world()
        .get::<Plan>(entity)
        .unwrap()
        .transition_token::<StatefulBehavior>()
        .unwrap();
    app.world_mut().resource_mut::<TypedRequests>().0.push((
        entity,
        Some(old),
        BehaviorState::Start,
        BehaviorState::Success,
    ));
    app.update();
    assert_eq!(
        app.world().get::<Plan>(entity).unwrap().state(),
        PlanState::Running
    );
    app.world_mut().resource_mut::<TypedRequests>().0.push((
        entity,
        Some(current),
        BehaviorState::Start,
        BehaviorState::Success,
    ));
    app.update();
    assert_eq!(
        app.world().get::<Plan>(entity).unwrap().state(),
        PlanState::Success
    );
}

#[test]
fn typed_transition_errors_clean_up_before_cancellation() {
    check_typed_transition_error(false);
    check_typed_transition_error(true);
}

fn check_typed_transition_error(unified: bool) {
    let mut builder = PlanBuilder::new();
    builder.begin_phase().unwrap();
    builder.push_behavior(&StatefulBehavior::new(1)).unwrap();
    builder.push_behavior(&EphemeralBehavior::new(2)).unwrap();
    builder.end_phase().unwrap();
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_behavior_transitions::<StatefulBehavior>()
        .init_resource::<TypedRequests>()
        .add_systems(Update, submit_typed_requests);
    app.world_mut()
        .resource_mut::<UnifiedBehaviorTransitions>()
        .0 = unified;
    let entity = app.world_mut().spawn(builder.build().unwrap()).id();
    app.update();
    let run = app.world().get::<Plan>(entity).unwrap().run_id().unwrap();
    app.world_mut().resource_mut::<TypedRequests>().0.push((
        entity,
        None,
        BehaviorState::Inactive,
        BehaviorState::Success,
    ));
    app.world_mut()
        .write_message(PlanCancellation::for_run(entity, run));
    app.update();
    let entity_ref = app.world().entity(entity);
    assert_eq!(entity_ref.get::<Plan>().unwrap().state(), PlanState::Error);
    assert_eq!(
        entity_ref.get::<StatefulBehavior>().unwrap().state,
        BehaviorState::Inactive
    );
    assert!(!entity_ref.contains::<EphemeralBehavior>());
    assert_eq!(
        app.world_mut()
            .resource_mut::<PlanErrorQueue>()
            .drain()
            .count(),
        1
    );
}

#[test]
fn plans_added_before_and_after_plugin_installation_are_admitted() {
    let mut app = App::new();
    let before = app
        .world_mut()
        .spawn(single_behavior_plan(&StatefulBehavior::new(1)))
        .id();
    app.add_plugins(BehaviorsPlugin);
    app.update();
    let after = app
        .world_mut()
        .spawn(single_behavior_plan(&StatefulBehavior::new(2)))
        .id();
    app.update();
    assert_eq!(
        app.world().get::<Plan>(before).unwrap().state(),
        PlanState::Running
    );
    assert_eq!(
        app.world().get::<Plan>(after).unwrap().state(),
        PlanState::Running
    );
}

#[test]
fn cloned_plan_payload_mutation_remains_copy_on_write() {
    let mut first = single_behavior_plan(&StatefulBehavior::new(1));
    let second = first.clone();
    let original = second.behavior_bytes(0).unwrap().to_vec();
    first.behavior_bytes_mut(0).unwrap()[0] ^= 1;
    assert_eq!(second.behavior_bytes(0).unwrap(), original);
    assert_ne!(
        first.behavior_bytes(0).unwrap(),
        second.behavior_bytes(0).unwrap()
    );
}

#[test]
fn binding_a_cloned_plan_preserves_the_template_and_rejects_size_changes() {
    let template = single_behavior_plan(&StatefulBehavior::new(1));
    let mut bound = template.clone();
    bound.bind_behavior(0, &StatefulBehavior::new(2)).unwrap();
    assert_eq!(
        StatefulBehavior::decode(template.behavior_bytes(0).unwrap())
            .unwrap()
            .value,
        1
    );
    assert_eq!(
        StatefulBehavior::decode(bound.behavior_bytes(0).unwrap())
            .unwrap()
            .value,
        2
    );
    let mut different_size = StatefulBehavior::new(3);
    different_size.label.push('x');
    assert!(matches!(
        bound.bind_behavior(0, &different_size),
        Err(BehaviorError::BehaviorPayloadSizeMismatch { .. })
    ));
    assert_eq!(
        StatefulBehavior::decode(bound.behavior_bytes(0).unwrap())
            .unwrap()
            .value,
        2
    );
}

#[test]
fn compact_runtime_preserves_repeated_behavior_operations() {
    let mut builder = PlanBuilder::new().with_compact_runtime();
    for value in [1, 2] {
        builder
            .begin_phase()
            .unwrap()
            .push_behavior(&StatefulBehavior::new(value))
            .unwrap()
            .end_phase()
            .unwrap();
    }
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .add_systems(Update, finish_stateful);
    let entity = app.world_mut().spawn(builder.build().unwrap()).id();
    app.update();
    assert_eq!(
        app.world().get::<StatefulBehavior>(entity).unwrap().value,
        2
    );
    app.update();
    assert_eq!(
        app.world().get::<Plan>(entity).unwrap().state(),
        PlanState::Success
    );
}

#[test]
fn wide_phase_slot_index_finds_late_behavior_types() {
    let mut builder = PlanBuilder::new().with_compact_runtime();
    builder.begin_phase().unwrap();
    builder
        .push_behavior(&Wide0 {
            state: BehaviorState::Inactive,
        })
        .unwrap();
    builder
        .push_behavior(&Wide1 {
            state: BehaviorState::Inactive,
        })
        .unwrap();
    builder
        .push_behavior(&Wide2 {
            state: BehaviorState::Inactive,
        })
        .unwrap();
    builder
        .push_behavior(&Wide3 {
            state: BehaviorState::Inactive,
        })
        .unwrap();
    builder
        .push_behavior(&Wide4 {
            state: BehaviorState::Inactive,
        })
        .unwrap();
    builder
        .push_behavior(&Wide5 {
            state: BehaviorState::Inactive,
        })
        .unwrap();
    builder
        .push_behavior(&Wide6 {
            state: BehaviorState::Inactive,
        })
        .unwrap();
    builder
        .push_behavior(&Wide7 {
            state: BehaviorState::Inactive,
        })
        .unwrap();
    builder
        .push_behavior(&Wide8 {
            state: BehaviorState::Inactive,
        })
        .unwrap();
    builder.end_phase().unwrap();
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin);
    let entity = app.world_mut().spawn(builder.build().unwrap()).id();
    app.update();
    assert!(app
        .world()
        .get::<Plan>(entity)
        .unwrap()
        .transition_token::<Wide8>()
        .is_some());
    Command::apply(
        BehaviorTransitionBatch::from(BehaviorTransition::new(
            entity,
            TypeId::of::<Wide8>(),
            BehaviorState::Start,
            BehaviorState::Success,
        )),
        app.world_mut(),
    );
    assert_eq!(
        app.world().get::<Plan>(entity).unwrap().progress().running,
        8
    );
}

#[test]
fn sparse_active_tracking_removes_despawned_entities() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .track_active_behaviors::<StatefulBehavior>();
    let entity = app
        .world_mut()
        .spawn(single_behavior_plan(&StatefulBehavior::new(1)))
        .id();
    app.update();
    assert_eq!(
        app.world()
            .resource::<ActiveBehaviors<StatefulBehavior>>()
            .iter()
            .collect::<Vec<_>>(),
        vec![entity]
    );
    app.world_mut().despawn(entity);
    app.update();
    assert!(app
        .world()
        .resource::<ActiveBehaviors<StatefulBehavior>>()
        .is_empty());
}

#[test]
fn sparse_tracking_keeps_reinserted_active_components() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .track_active_behaviors::<StatefulBehavior>();
    let entity = app
        .world_mut()
        .spawn(single_behavior_plan(&StatefulBehavior::new(1)))
        .id();
    app.update();
    app.world_mut()
        .entity_mut(entity)
        .remove::<StatefulBehavior>();
    let mut replacement = StatefulBehavior::new(2);
    replacement.state = BehaviorState::Running;
    app.world_mut().entity_mut(entity).insert(replacement);
    app.update();
    assert_eq!(
        app.world()
            .resource::<ActiveBehaviors<StatefulBehavior>>()
            .iter()
            .collect::<Vec<_>>(),
        vec![entity]
    );
}

#[test]
fn legacy_terminal_transition_removes_sparse_entry_before_siblings_finish() {
    let mut builder = PlanBuilder::new();
    builder.begin_phase().unwrap();
    builder.push_behavior(&StatefulBehavior::new(1)).unwrap();
    builder
        .push_behavior(&ReusableBehavior {
            data: vec![],
            state: BehaviorState::Inactive,
        })
        .unwrap();
    builder.end_phase().unwrap();
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .track_active_behaviors::<StatefulBehavior>();
    let entity = app.world_mut().spawn(builder.build().unwrap()).id();
    app.update();
    app.world_mut()
        .get_mut::<StatefulBehavior>(entity)
        .unwrap()
        .state = BehaviorState::Success;
    Command::apply(
        BehaviorTransitionBatch::from(BehaviorTransition::new(
            entity,
            TypeId::of::<StatefulBehavior>(),
            BehaviorState::Start,
            BehaviorState::Success,
        )),
        app.world_mut(),
    );
    assert!(app
        .world()
        .resource::<ActiveBehaviors<StatefulBehavior>>()
        .is_empty());
    assert_eq!(
        app.world().get::<Plan>(entity).unwrap().progress().running,
        1
    );
}

#[test]
fn typed_resident_lifecycle_completes_each_phase_before_advance_finishes() {
    let mut builder = PlanBuilder::new();
    for value in [1, 2] {
        builder.begin_phase().unwrap();
        builder
            .push_behavior(&StatefulBehavior::new(value))
            .unwrap();
        builder.end_phase().unwrap();
    }
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_behavior_lifecycle::<StatefulBehavior>()
        .track_active_behaviors::<StatefulBehavior>()
        .init_resource::<ObservedBehaviorValue>()
        .add_systems(
            PostUpdate,
            observe_after_advance.after(BehaviorsSet::Advance),
        );
    let entity = app
        .world_mut()
        .spawn((builder.build().unwrap(), StatefulBehavior::new(0)))
        .id();
    app.update();
    assert_eq!(
        app.world().get::<StatefulBehavior>(entity).unwrap().value,
        1
    );
    assert_eq!(
        app.world().get::<StatefulBehavior>(entity).unwrap().state,
        BehaviorState::Start
    );
    assert_eq!(
        app.world()
            .resource::<ActiveBehaviors<StatefulBehavior>>()
            .len(),
        1
    );

    Command::apply(
        BehaviorTransitionBatch::from(BehaviorTransition::new(
            entity,
            TypeId::of::<StatefulBehavior>(),
            BehaviorState::Start,
            BehaviorState::Success,
        )),
        app.world_mut(),
    );
    app.update();
    let behavior = app.world().get::<StatefulBehavior>(entity).unwrap();
    assert_eq!(behavior.value, 2);
    assert_eq!(behavior.state, BehaviorState::Start);
    assert_eq!(app.world().resource::<ObservedBehaviorValue>().0, Some(2));
    assert_eq!(
        app.world()
            .resource::<ActiveBehaviors<StatefulBehavior>>()
            .len(),
        1
    );
}

#[test]
fn typed_resident_lifecycle_reports_decode_failure_without_activating_component() {
    let behavior = BrokenBehavior {
        state: BehaviorState::Inactive,
    };
    let plan = single_behavior_plan(&behavior);
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_behavior_lifecycle::<BrokenBehavior>();
    let entity = app.world_mut().spawn((plan, behavior)).id();
    app.update();
    assert_eq!(
        app.world().get::<Plan>(entity).unwrap().state(),
        PlanState::Error
    );
    assert_eq!(
        app.world().get::<BrokenBehavior>(entity).unwrap().state,
        BehaviorState::Inactive
    );
    assert_eq!(
        app.world_mut()
            .resource_mut::<PlanErrorQueue>()
            .drain()
            .count(),
        1
    );
}

#[test]
fn typed_lifecycle_inserts_missing_components_and_reports_missing_decode_errors() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_behavior_lifecycle::<StatefulBehavior>()
        .register_behavior_lifecycle::<BrokenBehavior>();
    let valid = app
        .world_mut()
        .spawn(single_behavior_plan(&StatefulBehavior::new(42)))
        .id();
    let invalid = app
        .world_mut()
        .spawn(single_behavior_plan(&BrokenBehavior {
            state: BehaviorState::Inactive,
        }))
        .id();
    app.update();
    assert_eq!(
        app.world().get::<StatefulBehavior>(valid).unwrap().value,
        42
    );
    assert_eq!(
        app.world().get::<Plan>(invalid).unwrap().state(),
        PlanState::Error
    );
    assert!(app.world().get::<BrokenBehavior>(invalid).is_none());
    assert_eq!(
        app.world_mut()
            .resource_mut::<PlanErrorQueue>()
            .drain()
            .count(),
        1
    );
}

#[test]
fn typed_lifecycle_uses_decode_into_to_reuse_resident_capacity() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_behavior_lifecycle::<ReusableBehavior>();
    let plan = single_behavior_plan(&ReusableBehavior {
        data: vec![1, 2, 3],
        state: BehaviorState::Inactive,
    });
    let mut data = Vec::with_capacity(128);
    data.extend_from_slice(&[9, 9]);
    let pointer = data.as_ptr();
    let entity = app
        .world_mut()
        .spawn((
            plan,
            ReusableBehavior {
                data,
                state: BehaviorState::Inactive,
            },
        ))
        .id();
    app.update();
    let component = app.world().get::<ReusableBehavior>(entity).unwrap();
    assert_eq!(component.data, [1, 2, 3]);
    assert_eq!(component.data.as_ptr(), pointer);
    assert_eq!(component.state, BehaviorState::Start);
}

#[test]
fn derived_reuse_is_transactional_and_preserves_allocations() {
    let wanted = DerivedReusableBehavior {
        path: vec![1.0, 2.0, 3.0],
        label: "destination".into(),
        flag: true,
        state: BehaviorState::Inactive,
    };
    let mut bytes = vec![0; wanted.encode_len()];
    wanted.encode(&mut bytes).unwrap();
    let mut actual = DerivedReusableBehavior {
        path: Vec::with_capacity(64),
        label: String::with_capacity(64),
        flag: false,
        state: BehaviorState::Running,
    };
    actual.path.push(9.0);
    actual.label.push_str("old");
    let path_ptr = actual.path.as_ptr();
    let label_ptr = actual.label.as_ptr();
    let before = actual.clone();
    let mut invalid = bytes.clone();
    *invalid.last_mut().unwrap() = 2;
    assert!(actual.decode_into(&invalid).is_err());
    assert_eq!(actual, before);
    assert_eq!(actual.path.as_ptr(), path_ptr);
    assert_eq!(actual.label.as_ptr(), label_ptr);
    actual.decode_into(&bytes).unwrap();
    assert_eq!(actual, wanted);
    assert_eq!(actual.path.as_ptr(), path_ptr);
    assert_eq!(actual.label.as_ptr(), label_ptr);
}

#[test]
fn failure_behavior_state_codec_round_trips() {
    let mut bytes = [0];
    BehaviorState::Failure.encode(&mut bytes).unwrap();
    assert_eq!(
        BehaviorState::decode(&bytes, &mut 0).unwrap(),
        BehaviorState::Failure
    );
    PhaseStatus::Failure.encode(&mut bytes).unwrap();
    assert_eq!(
        PhaseStatus::decode(&bytes, &mut 0).unwrap(),
        PhaseStatus::Failure
    );
    PlanState::Failure.encode(&mut bytes).unwrap();
    assert_eq!(
        PlanState::decode(&bytes, &mut 0).unwrap(),
        PlanState::Failure
    );
}

#[test]
fn typed_pair_preserves_ordered_rollback_on_second_decode_failure() {
    let mut builder = PlanBuilder::new();
    builder.begin_phase().unwrap();
    builder.push_behavior(&StatefulBehavior::new(17)).unwrap();
    builder
        .push_behavior(&BrokenBehavior {
            state: BehaviorState::Inactive,
        })
        .unwrap();
    builder.end_phase().unwrap();
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_behavior_pair::<StatefulBehavior, BrokenBehavior>()
        .track_active_behaviors::<StatefulBehavior>();
    #[cfg(feature = "semantics")]
    app.register_semantic_behavior::<StatefulBehavior>()
        .register_semantic_behavior::<BrokenBehavior>();
    let entity = app
        .world_mut()
        .spawn((
            builder.build().unwrap(),
            StatefulBehavior::new(0),
            BrokenBehavior {
                state: BehaviorState::Inactive,
            },
        ))
        .id();
    app.update();
    let behavior = app.world().get::<StatefulBehavior>(entity).unwrap();
    assert_eq!(behavior.value, 17);
    assert_eq!(behavior.state, BehaviorState::Inactive);
    assert_eq!(
        app.world().get::<Plan>(entity).unwrap().state(),
        PlanState::Error
    );
    assert!(app
        .world()
        .resource::<ActiveBehaviors<StatefulBehavior>>()
        .is_empty());
    assert_eq!(
        app.world_mut()
            .resource_mut::<PlanErrorQueue>()
            .drain()
            .count(),
        1
    );
}

#[test]
fn typed_pair_exits_before_next_single_behavior_enters() {
    let mut builder = PlanBuilder::new();
    builder.begin_phase().unwrap();
    builder.push_behavior(&StatefulBehavior::new(1)).unwrap();
    builder
        .push_behavior(&ReusableBehavior {
            data: vec![2],
            state: BehaviorState::Inactive,
        })
        .unwrap();
    builder.end_phase().unwrap();
    builder.begin_phase().unwrap();
    builder.push_behavior(&StatefulBehavior::new(3)).unwrap();
    builder.end_phase().unwrap();
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_behavior_pair::<StatefulBehavior, ReusableBehavior>()
        .register_behavior_lifecycle::<StatefulBehavior>();
    #[cfg(feature = "semantics")]
    app.register_semantic_behavior::<StatefulBehavior>()
        .register_semantic_behavior::<ReusableBehavior>();
    let entity = app
        .world_mut()
        .spawn((
            builder.build().unwrap(),
            StatefulBehavior::new(0),
            ReusableBehavior {
                data: vec![],
                state: BehaviorState::Inactive,
            },
        ))
        .id();
    app.update();
    let mut batch = BehaviorTransitionBatch::new();
    batch.push(BehaviorTransition::new(
        entity,
        TypeId::of::<StatefulBehavior>(),
        BehaviorState::Start,
        BehaviorState::Success,
    ));
    batch.push(BehaviorTransition::new(
        entity,
        TypeId::of::<ReusableBehavior>(),
        BehaviorState::Start,
        BehaviorState::Success,
    ));
    Command::apply(batch, app.world_mut());
    app.update();
    assert_eq!(
        app.world().get::<StatefulBehavior>(entity).unwrap().value,
        3
    );
    assert_eq!(
        app.world().get::<StatefulBehavior>(entity).unwrap().state,
        BehaviorState::Start
    );
    assert_eq!(
        app.world().get::<ReusableBehavior>(entity).unwrap().state,
        BehaviorState::Inactive
    );
}

#[test]
fn typed_pair_falls_back_for_missing_components() {
    let mut builder = PlanBuilder::new();
    builder.begin_phase().unwrap();
    builder.push_behavior(&StatefulBehavior::new(4)).unwrap();
    builder
        .push_behavior(&ReusableBehavior {
            data: vec![5],
            state: BehaviorState::Inactive,
        })
        .unwrap();
    builder.end_phase().unwrap();
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_behavior_pair::<StatefulBehavior, ReusableBehavior>();
    #[cfg(feature = "semantics")]
    app.register_semantic_behavior::<StatefulBehavior>()
        .register_semantic_behavior::<ReusableBehavior>();
    let entity = app.world_mut().spawn(builder.build().unwrap()).id();
    app.update();
    assert_eq!(
        app.world().get::<StatefulBehavior>(entity).unwrap().state,
        BehaviorState::Start
    );
    assert_eq!(
        app.world().get::<ReusableBehavior>(entity).unwrap().state,
        BehaviorState::Start
    );
    assert_eq!(
        app.world().get::<Plan>(entity).unwrap().state(),
        PlanState::Running
    );
}

#[test]
fn typed_triple_rolls_back_all_prior_slots_on_failure() {
    let mut builder = PlanBuilder::new();
    builder
        .begin_phase()
        .unwrap()
        .push_behavior(&ReusableBehavior {
            data: vec![3],
            state: BehaviorState::Inactive,
        })
        .unwrap()
        .push_behavior(&StatefulBehavior::new(17))
        .unwrap()
        .push_behavior(&BrokenBehavior {
            state: BehaviorState::Inactive,
        })
        .unwrap()
        .end_phase()
        .unwrap();
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_behavior_triple::<StatefulBehavior, BrokenBehavior, ReusableBehavior>()
        .track_active_behaviors::<StatefulBehavior>()
        .track_active_behaviors::<ReusableBehavior>();
    #[cfg(feature = "semantics")]
    app.register_semantic_behavior::<StatefulBehavior>()
        .register_semantic_behavior::<BrokenBehavior>()
        .register_semantic_behavior::<ReusableBehavior>();
    let entity = app
        .world_mut()
        .spawn((
            builder.build().unwrap(),
            StatefulBehavior::new(0),
            BrokenBehavior {
                state: BehaviorState::Inactive,
            },
            ReusableBehavior {
                data: vec![],
                state: BehaviorState::Inactive,
            },
        ))
        .id();
    app.update();
    assert_eq!(
        app.world().get::<Plan>(entity).unwrap().state(),
        PlanState::Error
    );
    assert_eq!(
        app.world().get::<StatefulBehavior>(entity).unwrap().state,
        BehaviorState::Inactive
    );
    assert_eq!(
        app.world().get::<ReusableBehavior>(entity).unwrap().state,
        BehaviorState::Inactive
    );
    assert!(app
        .world()
        .resource::<ActiveBehaviors<StatefulBehavior>>()
        .is_empty());
    assert!(app
        .world()
        .resource::<ActiveBehaviors<ReusableBehavior>>()
        .is_empty());
    assert_eq!(app.world().resource::<PlanErrorQueue>().len(), 1);
}

#[test]
fn typed_triple_exits_before_reusing_a_component_in_the_next_phase() {
    let mut builder = PlanBuilder::new();
    builder
        .begin_phase()
        .unwrap()
        .push_behavior(&Wide2 {
            state: BehaviorState::Inactive,
        })
        .unwrap()
        .push_behavior(&Wide0 {
            state: BehaviorState::Inactive,
        })
        .unwrap()
        .push_behavior(&Wide1 {
            state: BehaviorState::Inactive,
        })
        .unwrap()
        .end_phase()
        .unwrap()
        .begin_phase()
        .unwrap()
        .push_behavior(&Wide0 {
            state: BehaviorState::Inactive,
        })
        .unwrap()
        .end_phase()
        .unwrap();
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_behavior_triple::<Wide0, Wide1, Wide2>()
        .register_behavior_lifecycle::<Wide0>();
    #[cfg(feature = "semantics")]
    app.register_semantic_behavior::<Wide0>()
        .register_semantic_behavior::<Wide1>()
        .register_semantic_behavior::<Wide2>();
    let entity = app
        .world_mut()
        .spawn((
            builder.build().unwrap(),
            Wide0 {
                state: BehaviorState::Inactive,
            },
            Wide1 {
                state: BehaviorState::Inactive,
            },
            Wide2 {
                state: BehaviorState::Inactive,
            },
        ))
        .id();
    app.update();
    let mut batch = BehaviorTransitionBatch::new();
    for kind in [
        TypeId::of::<Wide0>(),
        TypeId::of::<Wide1>(),
        TypeId::of::<Wide2>(),
    ] {
        batch.push(BehaviorTransition::new(
            entity,
            kind,
            BehaviorState::Start,
            BehaviorState::Success,
        ));
    }
    Command::apply(batch, app.world_mut());
    app.update();
    assert_eq!(
        app.world().get::<Wide0>(entity).unwrap().state,
        BehaviorState::Start
    );
    assert_eq!(
        app.world().get::<Wide1>(entity).unwrap().state,
        BehaviorState::Inactive
    );
    assert_eq!(
        app.world().get::<Wide2>(entity).unwrap().state,
        BehaviorState::Inactive
    );
}

#[test]
fn typed_triple_falls_back_when_components_are_missing() {
    let mut builder = PlanBuilder::new();
    builder
        .begin_phase()
        .unwrap()
        .push_behavior(&Wide0 {
            state: BehaviorState::Inactive,
        })
        .unwrap()
        .push_behavior(&Wide1 {
            state: BehaviorState::Inactive,
        })
        .unwrap()
        .push_behavior(&Wide2 {
            state: BehaviorState::Inactive,
        })
        .unwrap()
        .end_phase()
        .unwrap();
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_behavior_triple::<Wide0, Wide1, Wide2>();
    #[cfg(feature = "semantics")]
    app.register_semantic_behavior::<Wide0>()
        .register_semantic_behavior::<Wide1>()
        .register_semantic_behavior::<Wide2>();
    let entity = app.world_mut().spawn(builder.build().unwrap()).id();
    app.update();
    assert_eq!(
        app.world().get::<Wide0>(entity).unwrap().state,
        BehaviorState::Start
    );
    assert_eq!(
        app.world().get::<Wide1>(entity).unwrap().state,
        BehaviorState::Start
    );
    assert_eq!(
        app.world().get::<Wide2>(entity).unwrap().state,
        BehaviorState::Start
    );
}

fn finish_parallel(
    writer: ParallelBehaviorTransitionWriter<'_, ReusableBehavior>,
    mut query: Query<'_, '_, (Entity, &mut ReusableBehavior)>,
) {
    query.par_iter_mut().for_each_init(
        || writer.local(),
        |writer, (entity, mut behavior)| {
            if behavior.state == BehaviorState::Start {
                behavior.state = BehaviorState::Success;
                writer.push(entity, BehaviorState::Start, BehaviorState::Success);
            }
        },
    );
}

#[test]
fn parallel_activation_and_reduction_complete_large_single_type_burst() {
    bevy_tasks::ComputeTaskPool::get_or_init(|| {
        bevy_tasks::TaskPoolBuilder::new().num_threads(4).build()
    });
    let template = single_behavior_plan(&ReusableBehavior {
        data: vec![1, 2, 3],
        state: BehaviorState::Inactive,
    });
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_behavior_lifecycle::<ReusableBehavior>()
        .register_behavior_transitions::<ReusableBehavior>()
        .add_systems(Update, finish_parallel);
    *app.world_mut().resource_mut::<BehaviorParallelism>() = BehaviorParallelism {
        activation_threshold: Some(8192),
        reduction_threshold: Some(8192),
        drive_threshold: Some(8192),
    };
    app.world_mut().spawn_batch((0..66000).map(|_| {
        (
            template.clone(),
            ReusableBehavior {
                data: vec![],
                state: BehaviorState::Inactive,
            },
        )
    }));
    app.update();
    let mut query = app.world_mut().query::<(&Plan, &ReusableBehavior)>();
    assert_eq!(
        query
            .iter(app.world())
            .filter(|(plan, behavior)| plan.state() == PlanState::Success
                && behavior.state == BehaviorState::Inactive)
            .count(),
        66000
    );
    let ids = query
        .iter(app.world())
        .map(|(plan, _)| plan.run_id().unwrap())
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(ids.len(), 66000);
    assert_eq!(app.world().resource::<PlanCompletionQueue>().len(), 66000);
    assert!(app.world().resource::<PlanErrorQueue>().is_empty());
}

fn finish_wide0(
    mut writer: BehaviorTransitionWriter<Wide0>,
    mut query: Query<(Entity, &mut Wide0)>,
) {
    for (entity, mut action) in &mut query {
        if action.state == BehaviorState::Start {
            action.state = BehaviorState::Success;
            writer.push(entity, BehaviorState::Start, BehaviorState::Success);
        }
    }
}

fn finish_wide1(
    mut writer: BehaviorTransitionWriter<Wide1>,
    mut query: Query<(Entity, &mut Wide1)>,
) {
    for (entity, mut action) in &mut query {
        if action.state == BehaviorState::Start {
            action.state = BehaviorState::Success;
            writer.push(entity, BehaviorState::Start, BehaviorState::Success);
        }
    }
}

#[test]
fn unified_reduction_groups_behavior_types_and_cleans_active_sets() {
    bevy_tasks::ComputeTaskPool::get_or_init(|| {
        bevy_tasks::TaskPoolBuilder::new().num_threads(4).build()
    });
    let mut builder = PlanBuilder::new();
    builder
        .begin_phase()
        .unwrap()
        .push_behavior(&Wide0 {
            state: BehaviorState::Inactive,
        })
        .unwrap()
        .push_behavior(&Wide1 {
            state: BehaviorState::Inactive,
        })
        .unwrap()
        .end_phase()
        .unwrap();
    let plan = builder.build().unwrap();
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_behavior_pair::<Wide0, Wide1>()
        .register_behavior_transitions::<Wide0>()
        .register_behavior_transitions::<Wide1>()
        .track_active_behaviors::<Wide0>()
        .track_active_behaviors::<Wide1>()
        .add_systems(Update, (finish_wide0, finish_wide1));
    app.world_mut()
        .resource_mut::<UnifiedBehaviorTransitions>()
        .0 = true;
    app.world_mut()
        .resource_mut::<BehaviorParallelism>()
        .reduction_threshold = Some(1);
    app.world_mut().spawn_batch((0..1024).map(|_| {
        (
            plan.clone(),
            Wide0 {
                state: BehaviorState::Inactive,
            },
            Wide1 {
                state: BehaviorState::Inactive,
            },
        )
    }));
    app.update();
    let mut query = app.world_mut().query::<(&Plan, &Wide0, &Wide1)>();
    assert_eq!(
        query
            .iter(app.world())
            .filter(|(plan, a, b)| plan.state() == PlanState::Success
                && a.state == BehaviorState::Inactive
                && b.state == BehaviorState::Inactive)
            .count(),
        1024
    );
    assert!(app.world().resource::<ActiveBehaviors<Wide0>>().is_empty());
    assert!(app.world().resource::<ActiveBehaviors<Wide1>>().is_empty());
    assert!(app.world().resource::<PlanErrorQueue>().is_empty());
}

#[test]
fn parallel_plan_driver_preserves_ordered_fallback_rollback() {
    bevy_tasks::ComputeTaskPool::get_or_init(|| {
        bevy_tasks::TaskPoolBuilder::new().num_threads(4).build()
    });
    let mut builder = PlanBuilder::new();
    builder.begin_phase().unwrap();
    builder.push_behavior(&StatefulBehavior::new(9)).unwrap();
    builder
        .push_behavior(&BrokenBehavior {
            state: BehaviorState::Inactive,
        })
        .unwrap();
    builder.end_phase().unwrap();
    let plan = builder.build().unwrap();
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin);
    app.world_mut()
        .resource_mut::<BehaviorParallelism>()
        .drive_threshold = Some(1);
    app.world_mut()
        .spawn_batch((0..256).map(|_| (plan.clone(), StatefulBehavior::new(0))));
    app.update();
    let mut query = app.world_mut().query::<(&Plan, &StatefulBehavior)>();
    assert_eq!(
        query
            .iter(app.world())
            .filter(|(plan, component)| plan.state() == PlanState::Error
                && component.value == 9
                && component.state == BehaviorState::Inactive)
            .count(),
        256
    );
    assert_eq!(
        app.world_mut()
            .resource_mut::<PlanErrorQueue>()
            .drain()
            .count(),
        256
    );
    assert_eq!(app.world().resource::<PlanCompletionQueue>().len(), 256);
}

#[test]
fn typed_transition_token_rejects_the_previous_phase_of_the_same_run() {
    let mut builder = PlanBuilder::new();
    for value in [1, 2] {
        builder.begin_phase().unwrap();
        builder
            .push_behavior(&StatefulBehavior::new(value))
            .unwrap();
        builder.end_phase().unwrap();
    }
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_behavior_transitions::<StatefulBehavior>()
        .register_behavior_lifecycle::<StatefulBehavior>()
        .init_resource::<TypedRequests>()
        .add_systems(Update, submit_typed_requests);
    let entity = app
        .world_mut()
        .spawn((builder.build().unwrap(), StatefulBehavior::new(0)))
        .id();
    app.update();
    let old = app
        .world()
        .get::<Plan>(entity)
        .unwrap()
        .transition_token::<StatefulBehavior>()
        .unwrap();
    app.world_mut().resource_mut::<TypedRequests>().0.push((
        entity,
        Some(old),
        BehaviorState::Start,
        BehaviorState::Success,
    ));
    app.update();
    assert_eq!(app.world().get::<Plan>(entity).unwrap().current().index, 1);
    app.world_mut().resource_mut::<TypedRequests>().0.push((
        entity,
        Some(old),
        BehaviorState::Start,
        BehaviorState::Success,
    ));
    app.update();
    assert_eq!(
        app.world().get::<Plan>(entity).unwrap().state(),
        PlanState::Running
    );
    assert_eq!(
        app.world().get::<StatefulBehavior>(entity).unwrap().value,
        2
    );
}

#[cfg(feature = "semantics")]
#[test]
fn semantic_cache_revalidates_replaced_world_resources() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin);
    app.world_mut()
        .try_register_semantic_behavior::<StatefulBehavior>()
        .unwrap();
    app.world_mut()
        .insert_resource(SemanticComponents::default());
    app.world_mut()
        .try_register_semantic_behavior::<StatefulBehavior>()
        .unwrap();
    assert!(app
        .world()
        .resource::<SemanticComponents>()
        .component_id_of::<StatefulBehavior>()
        .is_some());
    app.world_mut().insert_resource(Semantics::default());
    app.world_mut()
        .try_register_semantic_behavior::<StatefulBehavior>()
        .unwrap();
    assert!(app.world().resource::<Semantics>().has_edge(
        StatefulBehavior::KIND,
        bevy_behaviors::__bevy_semantics::core::IS_A,
        BEHAVIOR
    ));
}

#[cfg(feature = "semantics")]
#[test]
fn typed_lifecycle_revalidates_semantic_replacement_between_waves() {
    let template = single_behavior_plan(&StatefulBehavior::new(7));
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_behavior_lifecycle::<StatefulBehavior>()
        .register_semantic_behavior::<StatefulBehavior>();
    app.world_mut()
        .spawn((template.clone(), StatefulBehavior::new(0)));
    app.update();
    app.world_mut().insert_resource(Semantics::default());
    app.world_mut()
        .insert_resource(SemanticComponents::default());
    let entity = app
        .world_mut()
        .spawn((template, StatefulBehavior::new(0)))
        .id();
    app.update();
    assert_eq!(
        app.world().get::<StatefulBehavior>(entity).unwrap().state,
        BehaviorState::Start
    );
    assert!(app.world().resource::<Semantics>().has_edge(
        StatefulBehavior::KIND,
        bevy_behaviors::__bevy_semantics::core::IS_A,
        BEHAVIOR
    ));
    assert!(app
        .world()
        .resource::<SemanticComponents>()
        .component_id_of::<StatefulBehavior>()
        .is_some());
}
