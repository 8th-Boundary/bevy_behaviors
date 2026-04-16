use bevy_app::{App, Plugin, PostUpdate, PreUpdate};
use bevy_ecs::prelude::{Commands, Entity, Query, ResMut};
use bevy_ecs::schedule::{IntoScheduleConfigs, SystemSet};

use crate::plan::{Plan, PlanCompletionQueue, PlanWorkQueue};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, SystemSet)]
pub enum BehaviorsSet {
    Activate,
    Finalize,
    Advance,
}

#[derive(bevy_ecs::prelude::Resource, Debug, Default)]
struct PlanClock {
    tick: u32,
}

pub struct BehaviorsPlugin;

impl Plugin for BehaviorsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlanClock>()
            .init_resource::<PlanWorkQueue>()
            .init_resource::<PlanCompletionQueue>()
            .configure_sets(PreUpdate, BehaviorsSet::Activate)
            .configure_sets(
                PostUpdate,
                (BehaviorsSet::Finalize, BehaviorsSet::Advance).chain(),
            )
            .add_systems(PreUpdate, advance_plan_clock.before(enqueue_added_plans))
            .add_systems(
                PreUpdate,
                (enqueue_added_plans, process_plan_queue_pre)
                    .chain()
                    .in_set(BehaviorsSet::Activate),
            )
            .add_systems(
                PostUpdate,
                process_plan_queue_post.in_set(BehaviorsSet::Advance),
            );
    }
}

fn advance_plan_clock(mut clock: ResMut<'_, PlanClock>) {
    clock.tick = clock.tick.wrapping_add(1);
}

fn enqueue_added_plans(
    mut queue: ResMut<'_, PlanWorkQueue>,
    plans: Query<'_, '_, Entity, bevy_ecs::query::Added<Plan>>,
) {
    for entity in &plans {
        queue.enqueue(entity);
    }
}

fn process_plan_queue_pre(
    clock: ResMut<'_, PlanClock>,
    commands: Commands<'_, '_>,
    queue: ResMut<'_, PlanWorkQueue>,
    completed: ResMut<'_, PlanCompletionQueue>,
    plans: Query<'_, '_, (Entity, &mut Plan)>,
) {
    process_plan_queue(clock, commands, queue, completed, plans);
}

fn process_plan_queue_post(
    clock: ResMut<'_, PlanClock>,
    commands: Commands<'_, '_>,
    queue: ResMut<'_, PlanWorkQueue>,
    completed: ResMut<'_, PlanCompletionQueue>,
    plans: Query<'_, '_, (Entity, &mut Plan)>,
) {
    process_plan_queue(clock, commands, queue, completed, plans);
}

fn process_plan_queue(
    clock: ResMut<'_, PlanClock>,
    mut commands: Commands<'_, '_>,
    mut queue: ResMut<'_, PlanWorkQueue>,
    mut completed: ResMut<'_, PlanCompletionQueue>,
    mut plans: Query<'_, '_, (Entity, &mut Plan)>,
) {
    for entity in queue.drain() {
        let Ok((entity, mut plan)) = plans.get_mut(entity) else {
            continue;
        };

        if let Err(error) = plan.drive(entity, &mut commands, clock.tick) {
            panic!("failed to drive queued plan for entity {entity:?}: {error}");
        }

        if plan.state.is_terminal() {
            completed.enqueue(entity);
        }
    }
}
