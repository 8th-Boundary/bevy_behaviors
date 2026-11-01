use std::time::Duration;

use bevy::prelude::*;
use bevy_behaviors::prelude::*;
use criterion::{black_box, BatchSize, BenchmarkId, Criterion, Throughput};

#[path = "../examples/stress/behaviors.rs"]
mod behaviors;
#[path = "../examples/stress/config.rs"]
mod config;
#[path = "../examples/stress/scene.rs"]
mod scene;
#[path = "../examples/stress/stats.rs"]
mod stats;
#[path = "../examples/stress/util.rs"]
mod util;

const FRAMES_PER_SAMPLE: usize = 32;

fn main() {
    if let Ok(value) = std::env::var("BEHAVIORS_BENCH_THREADS") {
        let threads: usize = value
            .parse()
            .expect("BEHAVIORS_BENCH_THREADS must be a positive integer");
        assert!(threads > 0, "BEHAVIORS_BENCH_THREADS must be positive");
        bevy_tasks::ComputeTaskPool::get_or_init(|| {
            bevy_tasks::TaskPoolBuilder::new()
                .num_threads(threads)
                .build()
        });
        println!("compute workers: {threads}");
    }
    behaviors::verify_semantic_identities();

    let config = config::BenchConfig::from_env("cargo bench -p bevy_behaviors --bench stress");

    println!(
        "behaviors criterion bench: entities={}, phases={}, min={}, max={}, offset={}, frames_per_sample={}",
        config.entities,
        config.phases,
        config.min_behaviors,
        config.max_behaviors,
        config.offset,
        FRAMES_PER_SAMPLE
    );

    if std::env::var_os("BEHAVIORS_BENCH_DESCRIBE").is_some() {
        describe_workload(&config);
        return;
    }

    let mut criterion = Criterion::default()
        .warm_up_time(Duration::from_millis(500))
        .measurement_time(Duration::from_secs(2))
        .sample_size(10)
        .without_plots();
    if let Ok(filter) = std::env::var("BEHAVIORS_BENCH_FILTER") {
        criterion = criterion.with_filter(filter);
    }
    if let Ok(name) = std::env::var("BEHAVIORS_BENCH_SAVE_BASELINE") {
        criterion = criterion.save_baseline(name);
    } else if let Ok(name) = std::env::var("BEHAVIORS_BENCH_COMPARE_BASELINE") {
        criterion = criterion.retain_baseline(name, true);
    }

    bench_app_construction(&mut criterion, &config);
    bench_scene_preparation(&mut criterion, &config);
    bench_spawn_application(&mut criterion, &config);
    bench_loop_updates(&mut criterion, &config);
    bench_first_activation(&mut criterion, &config);
    bench_first_activation_semantics_prewarmed(&mut criterion, &config);
    bench_first_activation_preloaded(&mut criterion, &config);
    bench_plan_cancellation(&mut criterion, &config);

    criterion.final_summary();
}

fn describe_workload(config: &config::BenchConfig) {
    let mut app = build_activation_app(config);
    if std::env::var_os("BEHAVIORS_BENCH_PRELOADED").is_some() {
        let setup = scene::prepare_preloaded_bench_setup(config)
            .expect("failed to prepare benchmark scene");
        app.world_mut().spawn_batch(setup.bundles);
    } else {
        let setup = scene::prepare_bench_setup(config).expect("failed to prepare benchmark scene");
        app.world_mut().spawn_batch(setup.bundles);
    }
    app.update();
    let mut query = app
        .world_mut()
        .query_filtered::<&Plan, With<scene::BenchEntity>>();
    let mut phase_slots = 0usize;
    let mut active_slots = 0usize;
    let mut completed_plans = 0usize;
    let mut inactive_plans = 0usize;
    for plan in query.iter(app.world()) {
        phase_slots += usize::from(plan.progress().total);
        active_slots += usize::from(plan.progress().running);
        completed_plans += usize::from(plan.state().is_terminal());
        inactive_plans += usize::from(plan.state() == PlanState::Inactive);
    }
    println!("after first update: {phase_slots} current-phase slots, {active_slots} active slots, {completed_plans} terminal plans, {inactive_plans} reset/inactive plans");
}

fn build_app(config: &config::BenchConfig) -> App {
    build_app_with_startup(config, true)
}

fn build_activation_app(config: &config::BenchConfig) -> App {
    build_app_with_startup(config, false)
}

fn build_prewarmed_activation_app(config: &config::BenchConfig) -> App {
    let mut app = build_activation_app(config);
    behaviors::register_stress_semantics(&mut app);
    app
}

fn build_app_with_startup(config: &config::BenchConfig, include_startup: bool) -> App {
    let mut app = App::new();

    app.insert_resource(*config);
    app.insert_resource(stats::BenchStats::default());
    app.add_plugins(BehaviorsPlugin);
    app.register_behavior_transitions::<behaviors::Translate>()
        .register_behavior_transitions::<behaviors::Rotate>()
        .register_behavior_transitions::<behaviors::Scale>()
        .register_behavior_transitions::<behaviors::Tint>();
    if std::env::var_os("BEHAVIORS_BENCH_TYPED_LIFECYCLE").is_some() {
        app.register_behavior_lifecycle::<behaviors::Translate>()
            .register_behavior_lifecycle::<behaviors::Rotate>()
            .register_behavior_lifecycle::<behaviors::Scale>()
            .register_behavior_lifecycle::<behaviors::Tint>();
    }
    if std::env::var_os("BEHAVIORS_BENCH_PREWARM").is_some() {
        behaviors::register_stress_semantics(&mut app);
    }
    if std::env::var_os("BEHAVIORS_BENCH_TYPED_PAIRS").is_some() {
        app.register_behavior_pair::<behaviors::Translate, behaviors::Rotate>()
            .register_behavior_pair::<behaviors::Translate, behaviors::Scale>()
            .register_behavior_pair::<behaviors::Translate, behaviors::Tint>()
            .register_behavior_pair::<behaviors::Rotate, behaviors::Scale>()
            .register_behavior_pair::<behaviors::Rotate, behaviors::Tint>()
            .register_behavior_pair::<behaviors::Scale, behaviors::Tint>();
    }
    if include_startup {
        app.add_systems(Startup, setup_bench_world_silent);
    }
    app.add_systems(
        Update,
        (
            behaviors::translate_system,
            behaviors::rotate_system,
            behaviors::scale_system,
            behaviors::tint_system,
        ),
    );
    app.add_systems(
        PostUpdate,
        scene::restart_looping_plans.after(BehaviorsSet::Advance),
    );

    app
}

fn setup_bench_world_silent(world: &mut World) {
    let config = *world.resource::<config::BenchConfig>();
    let setup = scene::prepare_bench_setup(&config).expect("failed to prepare benchmark scene");
    world.spawn_batch(setup.bundles);
}

fn bench_loop_updates(c: &mut Criterion, config: &config::BenchConfig) {
    let mut group = c.benchmark_group("behaviors_loop_updates");
    group.throughput(Throughput::Elements(
        (config.entities as u64).saturating_mul(FRAMES_PER_SAMPLE as u64),
    ));

    group.bench_function(
        BenchmarkId::new("steady_state", config_label(config)),
        |b| {
            b.iter_batched_ref(
                || {
                    let mut app = build_app(config);
                    app.update();
                    app
                },
                |app| {
                    for _ in 0..FRAMES_PER_SAMPLE {
                        app.update();
                    }

                    let loops_completed =
                        app.world().resource::<stats::BenchStats>().loops_completed;
                    black_box(loops_completed);
                },
                BatchSize::LargeInput,
            );
        },
    );

    group.finish();
}

fn bench_app_construction(c: &mut Criterion, config: &config::BenchConfig) {
    let mut group = c.benchmark_group("behaviors_app_construction");
    group.throughput(Throughput::Elements(1));

    group.bench_function(BenchmarkId::new("build_app", config_label(config)), |b| {
        b.iter_batched(
            || (),
            |()| black_box(build_app(config)),
            BatchSize::LargeInput,
        );
    });

    group.finish();
}

fn bench_scene_preparation(c: &mut Criterion, config: &config::BenchConfig) {
    let mut group = c.benchmark_group("behaviors_scene_preparation");
    group.throughput(Throughput::Elements(config.entities as u64));

    group.bench_function(BenchmarkId::new("build_data", config_label(config)), |b| {
        b.iter_batched(
            || (),
            |()| {
                black_box(
                    scene::prepare_bench_setup(config)
                        .expect("failed to prepare benchmark scene data"),
                )
            },
            BatchSize::LargeInput,
        );
    });

    group.finish();
}

fn bench_spawn_application(c: &mut Criterion, config: &config::BenchConfig) {
    let mut group = c.benchmark_group("behaviors_spawn_application");
    group.throughput(Throughput::Elements(config.entities as u64));

    group.bench_function(BenchmarkId::new("spawn_batch", config_label(config)), |b| {
        b.iter_batched(
            || scene::prepare_bench_setup(config).expect("failed to prepare benchmark scene data"),
            |setup| {
                let mut world = World::default();
                world.spawn_batch(setup.bundles);
                black_box(world)
            },
            BatchSize::LargeInput,
        );
    });

    group.finish();
}

fn bench_first_activation(c: &mut Criterion, config: &config::BenchConfig) {
    let mut group = c.benchmark_group("behaviors_first_activation");
    group.throughput(Throughput::Elements(config.entities as u64));

    group.bench_function(
        BenchmarkId::new("first_update", config_label(config)),
        |b| {
            b.iter_batched_ref(
                || {
                    let setup = scene::prepare_bench_setup(config)
                        .expect("failed to prepare benchmark scene data");
                    let mut app = build_activation_app(config);
                    app.world_mut().spawn_batch(setup.bundles);
                    app
                },
                |app| {
                    app.update();
                    let loops_completed =
                        app.world().resource::<stats::BenchStats>().loops_completed;
                    black_box(loops_completed);
                },
                BatchSize::LargeInput,
            );
        },
    );

    group.finish();
}

fn bench_first_activation_preloaded(c: &mut Criterion, config: &config::BenchConfig) {
    let mut group = c.benchmark_group("behaviors_first_activation_preloaded");
    group.throughput(Throughput::Elements(config.entities as u64));

    group.bench_function(
        BenchmarkId::new("first_update_preloaded", config_label(config)),
        |b| {
            b.iter_batched_ref(
                || {
                    let setup = scene::prepare_preloaded_bench_setup(config)
                        .expect("failed to prepare benchmark scene data");
                    let mut app = build_activation_app(config);
                    app.world_mut().spawn_batch(setup.bundles);
                    app
                },
                |app| {
                    app.update();
                    let loops_completed =
                        app.world().resource::<stats::BenchStats>().loops_completed;
                    black_box(loops_completed);
                },
                BatchSize::LargeInput,
            );
        },
    );

    group.finish();
}

fn bench_first_activation_semantics_prewarmed(c: &mut Criterion, config: &config::BenchConfig) {
    let mut group = c.benchmark_group("behaviors_first_activation_semantics_prewarmed");
    group.throughput(Throughput::Elements(config.entities as u64));

    group.bench_function(
        BenchmarkId::new("first_update", config_label(config)),
        |b| {
            b.iter_batched_ref(
                || {
                    let setup = scene::prepare_bench_setup(config)
                        .expect("failed to prepare benchmark scene data");
                    let mut app = build_prewarmed_activation_app(config);
                    app.world_mut().spawn_batch(setup.bundles);
                    app
                },
                |app| {
                    app.update();
                    let loops_completed =
                        app.world().resource::<stats::BenchStats>().loops_completed;
                    black_box(loops_completed);
                },
                BatchSize::LargeInput,
            );
        },
    );

    group.finish();
}

fn bench_plan_cancellation(c: &mut Criterion, config: &config::BenchConfig) {
    let mut group = c.benchmark_group("behaviors_plan_cancellation");
    group.throughput(Throughput::Elements(config.entities as u64));

    for targeted in [false, true] {
        let mut validation = prepare_cancellation_app(config, targeted);
        validation.update();
        let mut query = validation
            .world_mut()
            .query_filtered::<&Plan, With<scene::BenchEntity>>();
        assert_eq!(
            query
                .iter(validation.world())
                .filter(|plan| plan.state() == PlanState::Cancelled)
                .count(),
            config.entities
        );
        let label = if targeted {
            "targeted_run"
        } else {
            "current_run"
        };
        group.bench_function(BenchmarkId::new(label, config_label(config)), |b| {
            b.iter_batched_ref(
                || prepare_cancellation_app(config, targeted),
                |app| {
                    app.update();

                    black_box(app.world());
                },
                BatchSize::LargeInput,
            );
        });
    }

    group.finish();
}

fn prepare_cancellation_app(config: &config::BenchConfig, targeted: bool) -> App {
    let setup = scene::prepare_bench_setup(config).expect("failed to prepare benchmark scene data");
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin);

    let entities = app
        .world_mut()
        .spawn_batch(setup.bundles)
        .collect::<Vec<_>>();
    app.update();

    let cancellations = entities
        .into_iter()
        .map(|entity| {
            if targeted {
                let run_id = app
                    .world()
                    .entity(entity)
                    .get::<Plan>()
                    .and_then(Plan::run_id)
                    .expect("activated benchmark plan must have a run ID");
                PlanCancellation::for_run(entity, run_id)
            } else {
                PlanCancellation::new(entity)
            }
        })
        .collect::<Vec<_>>();

    app.world_mut().write_message_batch(cancellations);
    app
}

fn config_label(config: &config::BenchConfig) -> String {
    format!(
        "entities{}_phases{}_min{}_max{}_offset{}",
        config.entities, config.phases, config.min_behaviors, config.max_behaviors, config.offset
    )
}
