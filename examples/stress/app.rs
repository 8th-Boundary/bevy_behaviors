use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::prelude::*;
use bevy_behaviors::prelude::*;

#[path = "behaviors.rs"]
mod behaviors;
mod config;
mod scene;
#[allow(dead_code)]
#[path = "../shared/mod.rs"]
mod shared;
mod stats;
mod util;

pub(crate) fn run() {
    let config = config::BenchConfig::from_env("cargo run -p bevy_behaviors --example stress");

    println!(
        "behaviors stress bench: entities={}, phases={}, min={}, max={}, offset={}",
        config.entities, config.phases, config.min_behaviors, config.max_behaviors, config.offset
    );

    App::new()
        .insert_resource(config)
        .insert_resource(stats::BenchStats::default())
        .add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::ZERO)))
        .add_plugins(BehaviorsPlugin)
        .add_systems(Startup, scene::setup_bench)
        .add_systems(
            Update,
            (
                behaviors::translate_system,
                behaviors::rotate_system,
                behaviors::scale_system,
                behaviors::tint_system,
            ),
        )
        .add_systems(
            PostUpdate,
            scene::restart_looping_plans
                .after(BehaviorsSet::Finalize)
                .before(BehaviorsSet::Advance),
        )
        .add_systems(PostUpdate, stats::report_bench.after(BehaviorsSet::Advance))
        .run();
}
