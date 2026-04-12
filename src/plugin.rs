use bevy_app::{App, Plugin, PostUpdate, PreUpdate};
use bevy_ecs::prelude::{Commands, Entity, Query, ResMut};
use bevy_ecs::schedule::{IntoScheduleConfigs, SystemSet};

use crate::plan::{BehaviorPlan, BehaviorPlanCompletionQueue, BehaviorPlanWorkQueue};
use crate::BehaviorRegistry;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, SystemSet)]
pub enum BehaviorsSet {
    Activate,
    Finalize,
    Advance,
}

pub struct BehaviorsPlugin;

impl Plugin for BehaviorsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BehaviorRegistry>()
            .init_resource::<BehaviorPlanWorkQueue>()
            .init_resource::<BehaviorPlanCompletionQueue>()
            .configure_sets(PreUpdate, BehaviorsSet::Activate)
            .configure_sets(
                PostUpdate,
                (BehaviorsSet::Finalize, BehaviorsSet::Advance).chain(),
            )
            .add_systems(
                PreUpdate,
                (enqueue_added_queue_plans, process_queue_plans_pre)
                    .chain()
                    .in_set(BehaviorsSet::Activate),
            )
            .add_systems(
                PostUpdate,
                process_queue_plans_post.in_set(BehaviorsSet::Advance),
            );
    }
}

fn enqueue_added_queue_plans(
    mut queue: ResMut<'_, BehaviorPlanWorkQueue>,
    plans: Query<'_, '_, Entity, bevy_ecs::query::Added<BehaviorPlan>>,
) {
    for entity in &plans {
        queue.enqueue(entity);
    }
}

fn process_queue_plans_pre(
    commands: Commands<'_, '_>,
    queue: ResMut<'_, BehaviorPlanWorkQueue>,
    completed: ResMut<'_, BehaviorPlanCompletionQueue>,
    plans: Query<'_, '_, (Entity, &mut BehaviorPlan)>,
) {
    process_queue_plans(commands, queue, completed, plans);
}

fn process_queue_plans_post(
    commands: Commands<'_, '_>,
    queue: ResMut<'_, BehaviorPlanWorkQueue>,
    completed: ResMut<'_, BehaviorPlanCompletionQueue>,
    plans: Query<'_, '_, (Entity, &mut BehaviorPlan)>,
) {
    process_queue_plans(commands, queue, completed, plans);
}

fn process_queue_plans(
    mut commands: Commands<'_, '_>,
    mut queue: ResMut<'_, BehaviorPlanWorkQueue>,
    mut completed: ResMut<'_, BehaviorPlanCompletionQueue>,
    mut plans: Query<'_, '_, (Entity, &mut BehaviorPlan)>,
) {
    for entity in queue.drain() {
        let Ok((entity, mut plan)) = plans.get_mut(entity) else {
            continue;
        };

        if let Err(error) = plan.drive_plan(entity, &mut commands, true) {
            panic!("failed to drive queue plan for entity {entity:?}: {error}");
        }

        if plan.state.is_terminal() {
            completed.enqueue(entity);
        }
    }
}
