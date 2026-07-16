use std::any::TypeId;

use bevy::prelude::*;
use bevy_behaviors::prelude::*;
use bevy_semantics::{kind, Kind, SemanticComponent, SemanticComponents, Semantics};

const WAIT_FRAMES_KIND: Kind = kind!("WaitFrames");

#[derive(Component, Clone, Debug, Behavior)]
#[semantic(kind = "WaitFrames")]
struct WaitFrames {
    remaining: u32,
    #[behavior_state]
    state: BehaviorState,
}

impl WaitFrames {
    fn new(frames: u32) -> Self {
        Self {
            remaining: frames,
            state: BehaviorState::Inactive,
        }
    }
}

fn tick_wait_frames(
    mut commands: Commands,
    mut transitions: Local<BehaviorTransitionBatch>,
    mut behaviors: Query<(Entity, &mut WaitFrames)>,
) {
    transitions.clear();

    for (entity, mut behavior) in &mut behaviors {
        let from = behavior.state;

        if behavior.state == BehaviorState::Start {
            behavior.state = BehaviorState::Running;
        }

        if behavior.state == BehaviorState::Running {
            behavior.remaining = behavior.remaining.saturating_sub(1);
            if behavior.remaining == 0 {
                behavior.state = BehaviorState::Success;
            }
        }

        if behavior.state != from {
            transitions.push(BehaviorTransition::new(
                entity,
                TypeId::of::<WaitFrames>(),
                from,
                behavior.state,
            ));
        }
    }

    if !transitions.is_empty() {
        commands.queue(std::mem::take(&mut *transitions));
    }
}

fn build_plan() -> Result<Plan, BehaviorError> {
    let mut builder = PlanBuilder::new();

    builder.begin_phase()?;
    builder.push_behavior(&WaitFrames::new(2))?;
    builder.end_phase()?;

    builder.begin_phase()?;
    builder.push_behavior(&WaitFrames::new(1))?;
    builder.end_phase()?;

    builder.build()
}

fn main() {
    let plan = build_plan().expect("behavior plan must be valid");
    assert_eq!(WaitFrames::KIND, WAIT_FRAMES_KIND);
    assert!(plan
        .behaviors()
        .iter()
        .all(|entry| entry.kind == WAIT_FRAMES_KIND));

    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .add_systems(Update, tick_wait_frames);

    assert!(app.world().resource::<SemanticComponents>().is_empty());

    let entity = app.world_mut().spawn(plan).id();
    let mut semantic_component_registered = false;

    for _ in 0..8 {
        app.update();

        semantic_component_registered |= app
            .world()
            .resource::<SemanticComponents>()
            .component_id_of::<WaitFrames>()
            .is_some();

        if app.world().entity(entity).get::<Plan>().unwrap().state() == PlanState::Success {
            assert!(semantic_component_registered);
            let semantics = app.world().resource::<Semantics>();
            assert!(semantics.is_a(WaitFrames::KIND, BEHAVIOR));
            assert_eq!(
                semantics.targets(WaitFrames::KIND, USES_POLICY),
                vec![STATE_BASED_POLICY]
            );
            println!("plan completed; WaitFrames and its policy were registered automatically");
            return;
        }
    }

    panic!("plan did not complete within the expected number of updates");
}
