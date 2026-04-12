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

    bench_loop_updates(&mut criterion, &config);
    bench_setup_and_activation(&mut criterion, &config);

    criterion.final_summary();
}

fn build_app(config: &config::BenchConfig) -> App {
    let mut app = App::new();

    app.insert_resource(*config);
    app.insert_resource(stats::BenchStats::default());
    app.add_plugins(BehaviorsPlugin);
    app.add_systems(Startup, scene::setup_bench_world);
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
        scene::restart_looping_plans.after(BehaviorsSet::Finalize),
    );

    app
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

fn bench_setup_and_activation(c: &mut Criterion, config: &config::BenchConfig) {
    let mut group = c.benchmark_group("behaviors_setup_and_activation");
    group.throughput(Throughput::Elements(config.entities as u64));

    group.bench_function(BenchmarkId::new("build_app", config_label(config)), |b| {
        b.iter(|| {
            let mut app = build_app(config);
            app.update();
            let loops_completed = app.world().resource::<stats::BenchStats>().loops_completed;
            black_box(loops_completed);
        });
    });

    group.finish();
}

fn config_label(config: &config::BenchConfig) -> String {
    format!(
        "entities{}_phases{}_min{}_max{}_offset{}",
        config.entities, config.phases, config.min_behaviors, config.max_behaviors, config.offset
    )
}
