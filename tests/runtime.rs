#![cfg(feature = "derive")]

use std::any::TypeId;

use bevy_app::{App, Update};
use bevy_behaviors::prelude::*;
use bevy_ecs::prelude::*;
use bevy_ecs::system::Command;

#[derive(Component, Clone, Debug, PartialEq, Behavior)]
#[behavior_policy = "state_based"]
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
}

#[test]
fn activation_failure_marks_the_plan_and_is_reported() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin);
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

    let failures = app
        .world_mut()
        .resource_mut::<PlanFailureQueue>()
        .drain()
        .collect::<Vec<_>>();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].entity, entity);
    assert!(matches!(
        failures[0].error,
        BehaviorError::InvalidCodecValue {
            type_name: "BrokenBehavior",
            value: 99,
        }
    ));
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

    let failures = app
        .world_mut()
        .resource_mut::<PlanFailureQueue>()
        .drain()
        .collect::<Vec<_>>();
    assert!(matches!(
        failures.as_slice(),
        [PlanFailure {
            error: BehaviorError::BehaviorTransitionSourceMismatch { .. },
            ..
        }]
    ));
}
