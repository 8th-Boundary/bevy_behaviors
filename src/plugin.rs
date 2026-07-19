use bevy_app::{App, Plugin, PostUpdate, PreUpdate};
use bevy_ecs::prelude::{
    Commands, Entity, MessageReader, MessageWriter, Query, Res, ResMut, Resource,
};
use bevy_ecs::schedule::{IntoScheduleConfigs, SystemSet};
use bevy_ecs::system::SystemParam;

use crate::control::{PlanCancellation, PlanOutcome};
use crate::plan::{Plan, PlanCompletionQueue, PlanFailureQueue, PlanRunId, PlanWorkQueue};

/// Scheduling sets used by [`BehaviorsPlugin`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, SystemSet)]
pub enum BehaviorsSet {
    /// Activate plans and phases before user update systems.
    Activate,

    /// Reserved for user systems that finalize behavior transitions.
    Finalize,

    /// Apply external plan-control requests after user finalization.
    Control,

    /// Consume terminal transitions and advance plans.
    Advance,
}

#[derive(bevy_ecs::prelude::Resource, Debug, Default)]
struct PlanClock {
    tick: u32,
}

#[derive(Resource, Debug)]
struct PlanRunCounter {
    next: u64,
}

impl Default for PlanRunCounter {
    fn default() -> Self {
        Self { next: 1 }
    }
}

impl PlanRunCounter {
    fn allocate(&mut self) -> PlanRunId {
        let run_id = PlanRunId::from_raw(self.next);
        self.next = self.next.checked_add(1).unwrap_or(1);
        run_id
    }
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
            .init_resource::<PlanRunCounter>()
            .init_resource::<PlanWorkQueue>()
            .init_resource::<PlanCompletionQueue>()
            .init_resource::<PlanFailureQueue>()
            .add_message::<PlanCancellation>()
            .add_message::<PlanOutcome>()
            .configure_sets(PreUpdate, BehaviorsSet::Activate)
            .configure_sets(
                PostUpdate,
                (
                    BehaviorsSet::Finalize,
                    BehaviorsSet::Control,
                    BehaviorsSet::Advance,
                )
                    .chain(),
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
                process_plan_cancellations.in_set(BehaviorsSet::Control),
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

#[derive(SystemParam)]
struct PlanRuntimeParams<'w, 's> {
    clock: Res<'w, PlanClock>,
    run_counter: ResMut<'w, PlanRunCounter>,
    commands: Commands<'w, 's>,
    queue: ResMut<'w, PlanWorkQueue>,
    completed: ResMut<'w, PlanCompletionQueue>,
    failures: ResMut<'w, PlanFailureQueue>,
    outcomes: MessageWriter<'w, PlanOutcome>,
    plans: Query<'w, 's, (Entity, &'static mut Plan)>,
}

fn process_plan_queue_pre(params: PlanRuntimeParams<'_, '_>) {
    process_plan_queue(params);
}

fn process_plan_queue_post(params: PlanRuntimeParams<'_, '_>) {
    process_plan_queue(params);
}

fn process_plan_queue(mut params: PlanRuntimeParams<'_, '_>) {
    for entity in params.queue.drain() {
        let Ok((entity, mut plan)) = params.plans.get_mut(entity) else {
            continue;
        };

        if plan.run_id().is_none() {
            let run_id = params.run_counter.allocate();
            plan.ensure_run_id(run_id);
        }

        if let Err(error) = plan.drive(entity, &mut params.commands, params.clock.tick) {
            plan.mark_failed();
            params.failures.enqueue(entity, error);
        }

        if let Some((run_id, state)) = plan.take_unreported_outcome() {
            params.completed.enqueue(entity);
            params
                .outcomes
                .write(PlanOutcome::new(entity, run_id, state));
        }
    }
}

fn process_plan_cancellations(
    mut cancellations: MessageReader<'_, '_, PlanCancellation>,
    mut run_counter: ResMut<'_, PlanRunCounter>,
    mut queue: ResMut<'_, PlanWorkQueue>,
    mut plans: Query<'_, '_, &mut Plan>,
) {
    for cancellation in cancellations.read() {
        let Ok(mut plan) = plans.get_mut(cancellation.entity) else {
            continue;
        };

        if cancellation.run_id.is_none() && plan.run_id().is_none() {
            let run_id = run_counter.allocate();
            plan.ensure_run_id(run_id);
        }

        if plan.request_cancellation(cancellation.run_id) {
            queue.enqueue(cancellation.entity);
        }
    }
}
