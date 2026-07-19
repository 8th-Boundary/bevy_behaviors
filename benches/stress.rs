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

    let mut criterion = Criterion::default()
        .warm_up_time(Duration::from_secs(1))
        .measurement_time(Duration::from_secs(3))
        .sample_size(20);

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
            b.iter_batched(
                || {
                    let mut app = build_app(config);
                    app.update();
                    app
                },
                |mut app| {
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
        b.iter(|| {
            let _ = black_box(build_app(config));
        });
    });

    group.finish();
}

fn bench_scene_preparation(c: &mut Criterion, config: &config::BenchConfig) {
    let mut group = c.benchmark_group("behaviors_scene_preparation");
    group.throughput(Throughput::Elements(config.entities as u64));

    group.bench_function(BenchmarkId::new("build_data", config_label(config)), |b| {
        b.iter(|| {
            let setup =
                scene::prepare_bench_setup(config).expect("failed to prepare benchmark scene data");
            let _ = black_box(setup);
        });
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
                let _ = black_box(world);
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
        BenchmarkId::new("activation_only", config_label(config)),
        |b| {
            b.iter_batched(
                || {
                    let setup = scene::prepare_bench_setup(config)
                        .expect("failed to prepare benchmark scene data");
                    let mut app = build_activation_app(config);
                    app.world_mut().spawn_batch(setup.bundles);
                    app
                },
                |mut app| {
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
        BenchmarkId::new("activation_only_preloaded", config_label(config)),
        |b| {
            b.iter_batched(
                || {
                    let setup = scene::prepare_preloaded_bench_setup(config)
                        .expect("failed to prepare benchmark scene data");
                    let mut app = build_activation_app(config);
                    app.world_mut().spawn_batch(setup.bundles);
                    app
                },
                |mut app| {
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
        BenchmarkId::new("activation_only", config_label(config)),
        |b| {
            b.iter_batched(
                || {
                    let setup = scene::prepare_bench_setup(config)
                        .expect("failed to prepare benchmark scene data");
                    let mut app = build_prewarmed_activation_app(config);
                    app.world_mut().spawn_batch(setup.bundles);
                    app
                },
                |mut app| {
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
        let label = if targeted {
            "targeted_run"
        } else {
            "current_run"
        };
        group.bench_function(BenchmarkId::new(label, config_label(config)), |b| {
            b.iter_batched(
                || prepare_cancellation_app(config, targeted),
                |mut app| {
                    app.update();

                    let mut query = app
                        .world_mut()
                        .query_filtered::<&Plan, With<scene::BenchEntity>>();
                    let cancelled = query
                        .iter(app.world())
                        .filter(|plan| plan.state() == PlanState::Cancelled)
                        .count();
                    assert_eq!(cancelled, config.entities);
                    black_box(cancelled);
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
