//! Full update timings for continuously executing agents and completion bursts.
use std::{hint::black_box, time::Instant};

use bevy_app::{App, Update};
use bevy_behaviors::prelude::*;
use bevy_ecs::prelude::*;

#[derive(Component, Behavior)]
#[behavior_policy = "state_based"]
#[semantic(kind = "BehaviorContinuousBenchmark")]
struct Action {
    id: u32,
    value: u64,
    #[behavior_state]
    state: BehaviorState,
}

#[derive(Component, Behavior)]
#[behavior_policy = "state_based"]
#[semantic(kind = "BehaviorContinuousBenchmarkOther")]
struct OtherAction {
    id: u32,
    value: u64,
    #[behavior_state]
    state: BehaviorState,
}

#[derive(Resource)]
struct Scenario {
    percent: u32,
    work: u32,
    enabled: bool,
}

fn execute(
    scenario: Res<Scenario>,
    writer: ParallelBehaviorTransitionWriter<Action>,
    mut actions: Query<(Entity, &mut Action)>,
) {
    if !scenario.enabled {
        return;
    }
    actions.par_iter_mut().for_each_init(
        || writer.local(),
        |writer, (entity, mut action)| {
            if !action.state.is_active() {
                return;
            }
            let mut value = action.value;
            for _ in 0..scenario.work {
                value = black_box(value.wrapping_mul(6364136223846793005).wrapping_add(1));
            }
            action.value = value;
            let from = action.state;
            if action.id % 100 < scenario.percent {
                action.state = BehaviorState::Success;
                writer.push(entity, from, BehaviorState::Success);
            } else {
                action.state = BehaviorState::Running;
            }
        },
    );
}

fn execute_other(
    scenario: Res<Scenario>,
    writer: ParallelBehaviorTransitionWriter<OtherAction>,
    mut actions: Query<(Entity, &mut OtherAction)>,
) {
    if !scenario.enabled {
        return;
    }
    actions.par_iter_mut().for_each_init(
        || writer.local(),
        |writer, (entity, mut action)| {
            if !action.state.is_active() {
                return;
            }
            let mut value = action.value;
            for _ in 0..scenario.work {
                value = black_box(value.wrapping_mul(6364136223846793005).wrapping_add(1));
            }
            action.value = value;
            let from = action.state;
            if action.id % 100 < scenario.percent {
                action.state = BehaviorState::Success;
                writer.push(entity, from, BehaviorState::Success);
            } else {
                action.state = BehaviorState::Running;
            }
        },
    );
}

fn main() {
    let count: usize = env("BEHAVIORS_BENCH_ENTITIES", 500_000);
    let threads: usize = env("BEHAVIORS_BENCH_THREADS", 4);
    let percent: u32 = env("BEHAVIORS_BENCH_PERCENT", 0);
    let work: u32 = env("BEHAVIORS_BENCH_WORK", 8);
    let samples: usize = env("BEHAVIORS_BENCH_SAMPLES", 30);
    let two_types = std::env::var_os("BEHAVIORS_BENCH_TWO_TYPES").is_some();
    assert!(percent <= 100 && samples > 0);
    bevy_tasks::ComputeTaskPool::get_or_init(|| {
        bevy_tasks::TaskPoolBuilder::new()
            .num_threads(threads)
            .build()
    });
    let mut builder = PlanBuilder::new();
    builder
        .begin_phase()
        .unwrap()
        .push_behavior(&Action {
            id: 0,
            value: 1,
            state: BehaviorState::Inactive,
        })
        .unwrap();
    if two_types {
        builder
            .push_behavior(&OtherAction {
                id: 0,
                value: 1,
                state: BehaviorState::Inactive,
            })
            .unwrap();
    }
    builder.end_phase().unwrap();
    let template = builder.build().unwrap();
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_behavior_lifecycle::<Action>()
        .register_behavior_transitions::<Action>()
        .insert_resource(Scenario {
            percent,
            work,
            enabled: false,
        })
        .add_systems(Update, execute);
    if two_types {
        app.register_behavior_pair::<Action, OtherAction>()
            .register_behavior_transitions::<OtherAction>()
            .register_semantic_behavior::<Action>()
            .register_semantic_behavior::<OtherAction>()
            .add_systems(Update, execute_other);
    }
    if std::env::var_os("BEHAVIORS_BENCH_PARALLEL_ORCHESTRATION").is_some() {
        *app.world_mut().resource_mut::<BehaviorParallelism>() = BehaviorParallelism {
            activation_threshold: Some(8192),
            reduction_threshold: Some(8192),
            drive_threshold: Some(8192),
        };
    }
    if std::env::var_os("BEHAVIORS_BENCH_UNIFIED").is_some() {
        app.world_mut()
            .resource_mut::<UnifiedBehaviorTransitions>()
            .0 = true;
    }
    // Distinct payload IDs, shared plan metadata, and resident components.
    let entities: Vec<_> = app
        .world_mut()
        .spawn_batch((0..count).map(|id| {
            let mut plan = template.clone();
            plan.bind_behavior(
                0,
                &Action {
                    id: id as u32,
                    value: 1,
                    state: BehaviorState::Inactive,
                },
            )
            .unwrap();
            if two_types {
                plan.bind_behavior(
                    1,
                    &OtherAction {
                        id: id as u32,
                        value: 1,
                        state: BehaviorState::Inactive,
                    },
                )
                .unwrap();
            }
            (
                plan,
                Action {
                    id: id as u32,
                    value: 1,
                    state: BehaviorState::Inactive,
                },
            )
        }))
        .collect();
    if two_types {
        for (id, entity) in entities.into_iter().enumerate() {
            app.world_mut().entity_mut(entity).insert(OtherAction {
                id: id as u32,
                value: 1,
                state: BehaviorState::Inactive,
            });
        }
    }
    app.update();
    let mut timings = Vec::with_capacity(samples);
    for _ in 0..samples {
        app.world_mut().resource_mut::<Scenario>().enabled = true;
        let started = Instant::now();
        app.update();
        timings.push(started.elapsed().as_secs_f64() * 1000.0);
        app.world_mut().resource_mut::<Scenario>().enabled = false;
        let completed: Vec<Entity> = app
            .world_mut()
            .resource_mut::<PlanCompletionQueue>()
            .drain()
            .collect();
        let expected = (0..count).filter(|i| i % 100 < percent as usize).count();
        assert_eq!(completed.len(), expected);
        if !completed.is_empty() {
            for &entity in &completed {
                app.world_mut()
                    .get_mut::<Plan>(entity)
                    .unwrap()
                    .reset_runtime()
                    .unwrap();
            }
            {
                let mut queue = app.world_mut().resource_mut::<PlanWorkQueue>();
                for entity in completed {
                    queue.enqueue(entity);
                }
            }
            app.update();
        }
    }
    timings.sort_by(f64::total_cmp);
    let percentile = |p: f64| {
        timings[((samples as f64 * p).ceil() as usize)
            .saturating_sub(1)
            .min(samples - 1)]
    };
    println!("entities={count} types={} width={} workers={threads} completion={percent}% work_per_behavior={work} samples={samples} parallel_orchestration={} unified={} median_ms={:.3} p95_ms={:.3} p99_ms={:.3}", if two_types {2} else {1}, if two_types {2} else {1}, std::env::var_os("BEHAVIORS_BENCH_PARALLEL_ORCHESTRATION").is_some(), std::env::var_os("BEHAVIORS_BENCH_UNIFIED").is_some(), percentile(0.50), percentile(0.95), percentile(0.99));
}

fn env<T: std::str::FromStr>(name: &str, fallback: T) -> T
where
    T::Err: std::fmt::Debug,
{
    std::env::var(name)
        .ok()
        .map(|s| s.parse().unwrap())
        .unwrap_or(fallback)
}
