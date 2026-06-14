use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_behaviors::prelude::*;

use super::config::BenchConfig;
use super::scene::BenchEntity;

#[allow(dead_code)]
#[derive(Resource, Debug)]
pub(crate) struct BenchStats {
    started_at: Instant,
    last_report_at: Instant,
    pub loops_completed: u64,
    pub loops_since_report: u64,
}

impl Default for BenchStats {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            started_at: now,
            last_report_at: now,
            loops_completed: 0,
            loops_since_report: 0,
        }
    }
}

#[allow(dead_code)]
pub(crate) fn report_bench(
    config: Res<BenchConfig>,
    plans: Query<&Plan, With<BenchEntity>>,
    mut stats: ResMut<BenchStats>,
) {
    let now = Instant::now();
    let elapsed = now.duration_since(stats.last_report_at);
    if elapsed < Duration::from_secs(1) {
        return;
    }

    let mut active_plans = 0usize;
    let mut active_entries = 0usize;
    let mut remaining_entries = 0u64;
    let mut running_plans = 0usize;

    for plan in &plans {
        if plan.state().is_active() {
            active_plans += 1;
        }

        if plan.current().status.is_active() {
            active_entries += usize::from(plan.progress().running);
            remaining_entries += u64::from(plan.progress().running);
        }

        if plan.state().is_active() {
            running_plans += 1;
        }
    }

    let elapsed_secs = now.duration_since(stats.started_at).as_secs_f64();
    let loops_per_sec = stats.loops_since_report as f64 / elapsed.as_secs_f64();

    println!(
        "[{elapsed_secs:7.2}s] entities={} phases={} min={} max={} offset={} active_plans={} running_plans={} active_entries={} remaining_entries={} loops_total={} loops/s={loops_per_sec:.2}",
        config.entities,
        config.phases,
        config.min_behaviors,
        config.max_behaviors,
        config.offset,
        active_plans,
        running_plans,
        active_entries,
        remaining_entries,
        stats.loops_completed,
    );

    stats.last_report_at = now;
    stats.loops_since_report = 0;
}
