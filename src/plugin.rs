use bevy_app::{App, Plugin, PostUpdate, PreUpdate};
use bevy_ecs::prelude::{Commands, Entity, Query, Res, ResMut};
use bevy_ecs::schedule::{IntoScheduleConfigs, SystemSet};

use crate::plan::{Plan, PlanCompletionQueue, PlanFailureQueue, PlanWorkQueue};

/// Scheduling sets used by [`BehaviorsPlugin`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, SystemSet)]
pub enum BehaviorsSet {
    /// Activate plans and phases before user update systems.
    Activate,

    /// Reserved for user systems that finalize behavior transitions.
    Finalize,

    /// Consume terminal transitions and advance plans.
    Advance,
}

#[derive(bevy_ecs::prelude::Resource, Debug, Default)]
struct PlanClock {
    tick: u32,
}

/// Installs plan orchestration resources and systems.
#[derive(Default)]
pub struct BehaviorsPlugin;

impl Plugin for BehaviorsPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(feature = "semantics")]
        {
            if !app.is_plugin_added::<bevy_semantics::SemanticsPlugin>() {
                app.add_plugins(bevy_semantics::SemanticsPlugin);
            }
            crate::semantics::ensure_behavior_schema(app.world_mut())
                .expect("the built-in behavior semantic schema must be valid");
        }

        app.init_resource::<PlanClock>()
            .init_resource::<PlanWorkQueue>()
            .init_resource::<PlanCompletionQueue>()
            .init_resource::<PlanFailureQueue>()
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
    clock: Res<'_, PlanClock>,
    commands: Commands<'_, '_>,
    queue: ResMut<'_, PlanWorkQueue>,
    completed: ResMut<'_, PlanCompletionQueue>,
    failures: ResMut<'_, PlanFailureQueue>,
    plans: Query<'_, '_, (Entity, &mut Plan)>,
) {
    process_plan_queue(clock, commands, queue, completed, failures, plans);
}

fn process_plan_queue_post(
    clock: Res<'_, PlanClock>,
    commands: Commands<'_, '_>,
    queue: ResMut<'_, PlanWorkQueue>,
    completed: ResMut<'_, PlanCompletionQueue>,
    failures: ResMut<'_, PlanFailureQueue>,
    plans: Query<'_, '_, (Entity, &mut Plan)>,
) {
    process_plan_queue(clock, commands, queue, completed, failures, plans);
}

fn process_plan_queue(
    clock: Res<'_, PlanClock>,
    mut commands: Commands<'_, '_>,
    mut queue: ResMut<'_, PlanWorkQueue>,
    mut completed: ResMut<'_, PlanCompletionQueue>,
    mut failures: ResMut<'_, PlanFailureQueue>,
    mut plans: Query<'_, '_, (Entity, &mut Plan)>,
) {
    for entity in queue.drain() {
        let Ok((entity, mut plan)) = plans.get_mut(entity) else {
            continue;
        };

        if let Err(error) = plan.drive(entity, &mut commands, clock.tick) {
            plan.mark_failed();
            failures.enqueue(entity, error);
        }

        if plan.state().is_terminal() {
            completed.enqueue(entity);
        }
    }
}
