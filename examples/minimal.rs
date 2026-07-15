use std::any::TypeId;

use bevy::prelude::*;
use bevy_behaviors::prelude::*;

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
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .add_systems(Update, tick_wait_frames);

    let entity = app
        .world_mut()
        .spawn(build_plan().expect("behavior plan must be valid"))
        .id();

    for _ in 0..8 {
        app.update();
        if app.world().entity(entity).get::<Plan>().unwrap().state() == PlanState::Success {
            println!("plan completed successfully");
            return;
        }
    }

    panic!("plan did not complete within the expected number of updates");
}
