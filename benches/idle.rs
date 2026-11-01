//! Idle-plan admission overhead, without gameplay or world teardown in the timing.
use std::time::Duration;

use bevy_app::{App, PostUpdate};
use bevy_behaviors::prelude::*;
use bevy_ecs::prelude::{Component, Query, ResMut};
use bevy_ecs::schedule::IntoScheduleConfigs;
use criterion::{black_box, Criterion, Throughput};

#[derive(Component, Behavior)]
#[behavior_policy = "state_based"]
#[semantic(kind = "BenchIdle")]
struct IdleBehavior {
    #[behavior_state]
    state: BehaviorState,
}

fn reconcile(mut active: ResMut<ActiveBehaviors<IdleBehavior>>, query: Query<&IdleBehavior>) {
    active.reconcile(|entity| {
        query
            .get(entity)
            .is_ok_and(|behavior| behavior.state.is_active())
    });
}

fn main() {
    println!("Plan component size: {} bytes", std::mem::size_of::<Plan>());
    let count: usize = std::env::var("BEHAVIORS_BENCH_ENTITIES")
        .unwrap_or_else(|_| "100000".into())
        .parse()
        .expect("BEHAVIORS_BENCH_ENTITIES must be an integer");
    let mut builder = PlanBuilder::new();
    builder.begin_phase().unwrap();
    builder
        .push_behavior(&IdleBehavior {
            state: BehaviorState::Inactive,
        })
        .unwrap();
    builder.end_phase().unwrap();
    let template = builder.build().unwrap();
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin);
    if std::env::var_os("BEHAVIORS_BENCH_TRACK_ACTIVE").is_some() {
        app.track_active_behaviors::<IdleBehavior>();
        if std::env::var_os("BEHAVIORS_BENCH_RECONCILE").is_some() {
            app.add_systems(PostUpdate, reconcile.after(BehaviorsSet::Advance));
        }
    }
    app.world_mut()
        .spawn_batch((0..count).map(|_| template.clone()));
    app.update();
    if let Some(active) = app.world().get_resource::<ActiveBehaviors<IdleBehavior>>() {
        assert_eq!(active.len(), count);
    }
    let mut query = app.world_mut().query::<&Plan>();
    assert_eq!(
        query
            .iter(app.world())
            .filter(|p| p.state() == PlanState::Running)
            .count(),
        count
    );

    let mut criterion = Criterion::default()
        .warm_up_time(Duration::from_millis(500))
        .measurement_time(Duration::from_secs(2))
        .sample_size(20)
        .without_plots();
    if let Ok(name) = std::env::var("BEHAVIORS_BENCH_SAVE_BASELINE") {
        criterion = criterion.save_baseline(name);
    } else if let Ok(name) = std::env::var("BEHAVIORS_BENCH_COMPARE_BASELINE") {
        criterion = criterion.retain_baseline(name, true);
    }
    let mut group = criterion.benchmark_group("behaviors_idle_plans");
    group.throughput(Throughput::Elements(count as u64));
    group.bench_function(format!("entities{count}"), |b| {
        b.iter(|| {
            app.update();
            black_box(app.world());
        })
    });
    group.finish();
    criterion.final_summary();
}
