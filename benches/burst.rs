//! Single-type activation and completion bursts. Setup and teardown are untimed.
use bevy_app::{App, Update};
use bevy_behaviors::prelude::*;
use bevy_ecs::prelude::*;
use criterion::{black_box, BatchSize, Criterion, Throughput};
use std::time::Duration;

#[derive(Component, Behavior)]
#[behavior_policy = "state_based"]
#[semantic(kind = "BehaviorBurstBenchmark")]
struct BurstBehavior {
    value: u64,
    #[behavior_state]
    state: BehaviorState,
}

#[derive(Resource, Default)]
struct Complete(bool, usize);

fn simulate_work(behavior: &mut BurstBehavior, iterations: usize) {
    let mut value = behavior.value;
    for _ in 0..iterations {
        value = black_box(value.wrapping_mul(6364136223846793005).wrapping_add(1));
    }
    behavior.value = value;
}

fn finish(
    complete: Res<Complete>,
    mut writer: BehaviorTransitionWriter<BurstBehavior>,
    mut query: Query<(Entity, &mut BurstBehavior)>,
) {
    if !complete.0 {
        return;
    }
    for (entity, mut behavior) in &mut query {
        if behavior.state == BehaviorState::Start {
            simulate_work(&mut behavior, complete.1);
            behavior.state = BehaviorState::Success;
            writer.push(entity, BehaviorState::Start, BehaviorState::Success);
        }
    }
}

fn finish_parallel(
    complete: Res<Complete>,
    writer: ParallelBehaviorTransitionWriter<BurstBehavior>,
    mut query: Query<(Entity, &mut BurstBehavior)>,
) {
    if !complete.0 {
        return;
    }
    query.par_iter_mut().for_each_init(
        || writer.local(),
        |writer, (entity, mut behavior)| {
            if behavior.state == BehaviorState::Start {
                simulate_work(&mut behavior, complete.1);
                behavior.state = BehaviorState::Success;
                writer.push(entity, BehaviorState::Start, BehaviorState::Success);
            }
        },
    );
}

fn app(count: usize, completion: bool, parallel_producer: bool) -> App {
    let mut builder = PlanBuilder::new();
    builder
        .begin_phase()
        .unwrap()
        .push_behavior(&BurstBehavior {
            value: 42,
            state: BehaviorState::Inactive,
        })
        .unwrap()
        .end_phase()
        .unwrap();
    let template = builder.build().unwrap();
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_behavior_lifecycle::<BurstBehavior>()
        .register_behavior_transitions::<BurstBehavior>()
        .init_resource::<Complete>();
    if parallel_producer {
        app.add_systems(Update, finish_parallel);
    } else {
        app.add_systems(Update, finish);
    }
    if std::env::var_os("BEHAVIORS_BENCH_PARALLEL_ORCHESTRATION").is_some() {
        *app.world_mut().resource_mut::<BehaviorParallelism>() = BehaviorParallelism {
            activation_threshold: Some(8192),
            reduction_threshold: Some(8192),
            drive_threshold: Some(8192),
        };
    }
    app.world_mut().spawn_batch((0..count).map(|_| {
        (
            template.clone(),
            BurstBehavior {
                value: 0,
                state: BehaviorState::Inactive,
            },
        )
    }));
    if completion {
        app.update();
        let mut complete = app.world_mut().resource_mut::<Complete>();
        complete.0 = true;
        complete.1 = std::env::var("BEHAVIORS_BENCH_WORK")
            .unwrap_or_else(|_| "0".into())
            .parse()
            .unwrap();
    }
    app
}

fn main() {
    let threads = std::env::var("BEHAVIORS_BENCH_THREADS")
        .unwrap_or_else(|_| "4".into())
        .parse::<usize>()
        .unwrap();
    let count = std::env::var("BEHAVIORS_BENCH_ENTITIES")
        .unwrap_or_else(|_| "100000".into())
        .parse::<usize>()
        .unwrap();
    let parallel_producer = std::env::var_os("BEHAVIORS_BENCH_PARALLEL_PRODUCER").is_some();
    bevy_tasks::ComputeTaskPool::get_or_init(|| {
        bevy_tasks::TaskPoolBuilder::new()
            .num_threads(threads)
            .build()
    });
    let work = std::env::var("BEHAVIORS_BENCH_WORK").unwrap_or_else(|_| "0".into());
    println!("entities={count}, behavior_types=1, phase_width=1, workers={threads}, parallel_producer={parallel_producer}, work_iterations={work}");
    let mut c = Criterion::default()
        .warm_up_time(Duration::from_millis(500))
        .measurement_time(Duration::from_secs(2))
        .sample_size(10)
        .without_plots();
    if let Ok(filter) = std::env::var("BEHAVIORS_BENCH_FILTER") {
        c = c.with_filter(filter);
    }
    if let Ok(name) = std::env::var("BEHAVIORS_BENCH_SAVE_BASELINE") {
        c = c.save_baseline(name);
    }
    if let Ok(name) = std::env::var("BEHAVIORS_BENCH_COMPARE_BASELINE") {
        c = c.retain_baseline(name, true);
    }
    let mut group = c.benchmark_group("behavior_burst");
    group.throughput(Throughput::Elements(count as u64));
    for completion in [false, true] {
        let mut validation = app(count, completion, parallel_producer);
        validation.update();
        let mut query = validation.world_mut().query::<&Plan>();
        let state = if completion {
            PlanState::Success
        } else {
            PlanState::Running
        };
        assert_eq!(
            query
                .iter(validation.world())
                .filter(|plan| plan.state() == state)
                .count(),
            count
        );
        drop(validation);
        group.bench_function(
            if completion {
                "completion"
            } else {
                "activation"
            },
            |b| {
                b.iter_batched_ref(
                    || app(count, completion, parallel_producer),
                    |app| {
                        app.update();
                        black_box(app.world());
                    },
                    BatchSize::LargeInput,
                );
            },
        );
    }
    group.finish();
    c.final_summary();
}
