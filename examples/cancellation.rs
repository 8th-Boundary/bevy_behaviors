use std::any::TypeId;

use bevy::prelude::*;
use bevy_behaviors::prelude::*;

#[derive(Component, Clone, Debug, Behavior)]
#[behavior_policy = "state_based"]
#[semantic(kind = "WaitForExternalSignal")]
struct WaitForExternalSignal {
    #[behavior_state]
    state: BehaviorState,
}

#[derive(Resource, Default)]
struct CancellationIssued(bool);

#[derive(Resource, Default)]
struct PrimaryOutcomes(Vec<PlanOutcome>);

#[derive(Resource, Default)]
struct SecondaryOutcomes(Vec<PlanOutcome>);

fn start_waiting(
    mut commands: Commands,
    mut behaviors: Query<(Entity, &mut WaitForExternalSignal)>,
) {
    for (entity, mut behavior) in &mut behaviors {
        if behavior.state != BehaviorState::Start {
            continue;
        }

        behavior.state = BehaviorState::Running;
        commands.queue(BehaviorTransitionBatch::from(BehaviorTransition::new(
            entity,
            TypeId::of::<WaitForExternalSignal>(),
            BehaviorState::Start,
            BehaviorState::Running,
        )));
    }
}

fn cancel_current_plan_once(
    mut issued: ResMut<CancellationIssued>,
    mut cancellations: MessageWriter<PlanCancellation>,
    plans: Query<(Entity, &Plan)>,
) {
    if issued.0 {
        return;
    }

    for (entity, plan) in &plans {
        let Some(run_id) = plan.run_id() else {
            continue;
        };

        cancellations.write(PlanCancellation::for_run(entity, run_id));
        issued.0 = true;
        println!("requested cancellation for entity {entity:?}, run {run_id}");
        break;
    }
}

fn observe_primary(
    mut outcomes: MessageReader<PlanOutcome>,
    mut observed: ResMut<PrimaryOutcomes>,
) {
    observed.0.extend(outcomes.read().copied());
}

fn observe_secondary(
    mut outcomes: MessageReader<PlanOutcome>,
    mut observed: ResMut<SecondaryOutcomes>,
) {
    observed.0.extend(outcomes.read().copied());
}

fn build_plan() -> Result<Plan, BehaviorError> {
    let mut builder = PlanBuilder::new();
    builder.begin_phase()?;
    builder.push_behavior(&WaitForExternalSignal {
        state: BehaviorState::Inactive,
    })?;
    builder.end_phase()?;
    builder.build()
}

fn main() {
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .init_resource::<CancellationIssued>()
        .init_resource::<PrimaryOutcomes>()
        .init_resource::<SecondaryOutcomes>()
        .add_systems(Update, (start_waiting, cancel_current_plan_once))
        .add_systems(
            PostUpdate,
            (observe_primary, observe_secondary).after(BehaviorsSet::Advance),
        );

    let entity = app
        .world_mut()
        .spawn(build_plan().expect("behavior plan must be valid"))
        .id();

    app.update();

    let plan = app.world().entity(entity).get::<Plan>().unwrap();
    assert_eq!(plan.state(), PlanState::Cancelled);
    assert_eq!(app.world().resource::<PrimaryOutcomes>().0.len(), 1);
    assert_eq!(app.world().resource::<SecondaryOutcomes>().0.len(), 1);
    assert_eq!(
        app.world().resource::<PrimaryOutcomes>().0,
        app.world().resource::<SecondaryOutcomes>().0
    );

    println!(
        "both independent readers observed {:?}",
        app.world().resource::<PrimaryOutcomes>().0[0]
    );
}
