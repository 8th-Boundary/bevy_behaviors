use bevy_app::{App, Plugin, PostUpdate, PreUpdate};
use bevy_ecs::prelude::{
    Commands, Entity, Local, MessageReader, MessageWriter, Query, Res, ResMut, Resource, With,
};
use bevy_ecs::schedule::{InternedScheduleLabel, IntoScheduleConfigs, ScheduleLabel, SystemSet};
use bevy_ecs::system::{ParallelCommands, SystemParam};
use bevy_utils::Parallel;

use crate::control::{PlanCancellation, PlanOutcome};
use crate::lifecycle::{LifecycleBatches, LifecycleRegistry};
use crate::plan::{
    EntityWaveSet, Plan, PlanCompletionQueue, PlanErrorQueue, PlanRunId, PlanWorkQueue,
};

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

/// Optional parallel processing thresholds for large lifecycle and transition batches.
///
/// Defaults to serial orchestration, which avoids task and grouping overhead for
/// inexpensive behaviors. Set a threshold to `Some(minimum_batch_size)` after
/// benchmarking the application's workload. Gameplay systems can use parallel
/// queries and parallel transition writers independently of these settings.
#[derive(Resource, Debug, Clone, Default)]
pub struct BehaviorParallelism {
    /// Minimum resident activation requests needed to use parallel iteration.
    pub activation_threshold: Option<usize>,
    /// Minimum queued transitions needed to use entity-grouped parallel reduction.
    pub reduction_threshold: Option<usize>,
    /// Minimum queued plans needed to drive independent entities in parallel.
    /// Deferred commands for different entities may be applied in a different order.
    pub drive_threshold: Option<usize>,
}

/// Schedules used for behavior activation and completion. Insert before registering
/// the plugin and behavior types; defaults to `PreUpdate` and `PostUpdate`.
#[derive(Resource, Clone, Copy)]
pub struct BehaviorSchedules {
    pub(crate) activation: InternedScheduleLabel,
    pub(crate) completion: InternedScheduleLabel,
}

impl BehaviorSchedules {
    pub fn new(activation: impl ScheduleLabel, completion: impl ScheduleLabel) -> Self {
        let activation = activation.intern();
        let completion = completion.intern();
        assert_ne!(
            activation, completion,
            "activation and completion require distinct schedules"
        );
        Self {
            activation,
            completion,
        }
    }
}
impl Default for BehaviorSchedules {
    fn default() -> Self {
        Self::new(PreUpdate, PostUpdate)
    }
}

pub(crate) fn behavior_schedules(app: &App) -> BehaviorSchedules {
    app.world()
        .get_resource::<BehaviorSchedules>()
        .copied()
        .unwrap_or_default()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, SystemSet)]
pub(crate) enum LifecycleSet {
    Drive,
    Validate,
    Exit,
    Enter,
    Finish,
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
        app.init_resource::<BehaviorSchedules>();
        let schedules = behavior_schedules(app);
        crate::transitions::install_unified(app);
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
            .init_resource::<PlanErrorQueue>()
            .init_resource::<LifecycleRegistry>()
            .init_resource::<BehaviorParallelism>()
            .add_message::<PlanCancellation>()
            .add_message::<PlanOutcome>()
            .configure_sets(schedules.activation, BehaviorsSet::Activate)
            .configure_sets(
                schedules.activation,
                (
                    LifecycleSet::Drive,
                    LifecycleSet::Validate,
                    LifecycleSet::Exit,
                    LifecycleSet::Enter,
                    LifecycleSet::Finish,
                )
                    .chain()
                    .in_set(BehaviorsSet::Activate),
            )
            .configure_sets(
                schedules.completion,
                (
                    BehaviorsSet::Finalize,
                    BehaviorsSet::Control,
                    BehaviorsSet::Advance,
                )
                    .chain(),
            )
            .configure_sets(
                schedules.completion,
                (
                    LifecycleSet::Drive,
                    LifecycleSet::Validate,
                    LifecycleSet::Exit,
                    LifecycleSet::Enter,
                    LifecycleSet::Finish,
                )
                    .chain()
                    .in_set(BehaviorsSet::Advance),
            )
            .add_systems(
                schedules.activation,
                advance_plan_clock.before(enqueue_added_plans),
            )
            .add_systems(
                schedules.activation,
                (enqueue_added_plans, process_plan_queue_pre)
                    .chain()
                    .in_set(LifecycleSet::Drive),
            )
            .add_systems(
                schedules.completion,
                process_plan_cancellations.in_set(BehaviorsSet::Control),
            )
            .add_systems(
                schedules.completion,
                process_plan_queue_post.in_set(LifecycleSet::Drive),
            )
            .add_systems(
                schedules.activation,
                bevy_ecs::schedule::ApplyDeferred.in_set(LifecycleSet::Finish),
            )
            .add_systems(
                schedules.completion,
                bevy_ecs::schedule::ApplyDeferred.in_set(LifecycleSet::Finish),
            );
    }
}

fn advance_plan_clock(mut clock: ResMut<'_, PlanClock>) {
    clock.tick = clock.tick.wrapping_add(1);
}

fn enqueue_added_plans(
    mut queue: ResMut<'_, PlanWorkQueue>,
    plans: Query<'_, '_, Entity, With<Plan>>,
    mut initialized: Local<'_, bool>,
) {
    // Pick up plans inserted before the plugin was installed. Subsequent
    // additions are admitted by Plan's component hook without a world scan.
    if *initialized {
        return;
    }
    *initialized = true;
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
    errors: ResMut<'w, PlanErrorQueue>,
    outcomes: MessageWriter<'w, PlanOutcome>,
    plans: Query<'w, 's, (Entity, &'static mut Plan)>,
    lifecycle: Res<'w, LifecycleRegistry>,
    batches: Local<'s, LifecycleBatches>,
    parallelism: Res<'w, BehaviorParallelism>,
    parallel_commands: ParallelCommands<'w, 's>,
    scratch: Local<'s, ParallelPlanScratch>,
}

#[derive(Default)]
struct ParallelPlanScratch {
    entities: EntityWaveSet,
    workers: Parallel<PlanWorkerScratch>,
}

#[derive(Default)]
struct PlanWorkerScratch {
    batches: LifecycleBatches,
    errors: Vec<(Entity, crate::BehaviorError)>,
    outcomes: Vec<PlanOutcome>,
}

fn process_plan_queue_pre(params: PlanRuntimeParams<'_, '_>) {
    process_plan_queue(params);
}

fn process_plan_queue_post(params: PlanRuntimeParams<'_, '_>) {
    process_plan_queue(params);
}

fn process_plan_queue(mut params: PlanRuntimeParams<'_, '_>) {
    if params
        .parallelism
        .drive_threshold
        .is_some_and(|threshold| params.queue.len() >= threshold)
        && bevy_tasks::ComputeTaskPool::get().thread_num() > 1
        && params.queue.len().saturating_mul(4) >= params.plans.iter().len()
    {
        params.scratch.entities.clear();
        for entity in params.queue.drain() {
            params.scratch.entities.insert(entity);
        }
        let entities = &params.scratch.entities;
        let workers = &params.scratch.workers;
        let lifecycle = &*params.lifecycle;
        let commands = &params.parallel_commands;
        let tick = params.clock.tick;
        let next_id = std::sync::atomic::AtomicU64::new(params.run_counter.next);
        params.plans.par_iter_mut().for_each_init(
            || workers.borrow_local_mut(),
            |worker, (entity, mut plan)| {
                if !entities.contains(entity) {
                    return;
                }
                if plan.run_id().is_none() {
                    let id = next_id
                        .fetch_update(
                            std::sync::atomic::Ordering::Relaxed,
                            std::sync::atomic::Ordering::Relaxed,
                            |id| Some(id.checked_add(1).unwrap_or(1)),
                        )
                        .expect("run ID allocation always succeeds");
                    plan.ensure_run_id(PlanRunId::from_raw(id));
                }
                let result = commands.command_scope(|mut commands| {
                    plan.drive(entity, &mut commands, tick, lifecycle, &mut worker.batches)
                });
                if let Err(error) = result {
                    plan.mark_failed();
                    worker.errors.push((entity, error));
                }
                if let Some((run_id, state)) = plan.take_unreported_outcome() {
                    worker
                        .outcomes
                        .push(PlanOutcome::new(entity, run_id, state));
                }
            },
        );
        params.run_counter.next = next_id.into_inner();
        for worker in params.scratch.workers.iter_mut() {
            params.lifecycle.flush(&mut worker.batches);
            for (entity, error) in worker.errors.drain(..) {
                params.errors.enqueue(entity, error);
            }
            for outcome in worker.outcomes.drain(..) {
                params.completed.enqueue(outcome.entity);
                params.outcomes.write(outcome);
            }
        }
        return;
    }
    for entity in params.queue.drain() {
        let Ok((entity, mut plan)) = params.plans.get_mut(entity) else {
            continue;
        };

        if plan.run_id().is_none() {
            let run_id = params.run_counter.allocate();
            plan.ensure_run_id(run_id);
        }

        if let Err(error) = plan.drive(
            entity,
            &mut params.commands,
            params.clock.tick,
            &params.lifecycle,
            &mut params.batches,
        ) {
            plan.mark_failed();
            params.errors.enqueue(entity, error);
        }

        if let Some((run_id, state)) = plan.take_unreported_outcome() {
            params.completed.enqueue(entity);
            params
                .outcomes
                .write(PlanOutcome::new(entity, run_id, state));
        }
    }
    params.lifecycle.flush(&mut params.batches);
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
