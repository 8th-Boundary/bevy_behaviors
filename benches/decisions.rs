//! Scheduler-only overhead with staggered recurring decision wakeups.
use bevy_app::{App, Update};
use bevy_behaviors::{DecisionQueue, DecisionSchedulingPlugin};
use bevy_ecs::prelude::*;
use std::{hint::black_box, time::Instant};

#[derive(Resource, Default)]
struct Counts(usize);

fn process(mut queue: ResMut<DecisionQueue>, mut counts: ResMut<Counts>) {
    let mut count = 0;
    while let Some(entity) = queue.pop_ready() {
        black_box(entity);
        count += 1;
        queue.schedule_after(entity, 6);
    }
    counts.0 = count;
}

fn main() {
    let count: usize = std::env::var("BEHAVIORS_BENCH_ENTITIES")
        .unwrap_or_else(|_| "500000".into())
        .parse()
        .unwrap();
    let samples: usize = std::env::var("BEHAVIORS_BENCH_SAMPLES")
        .unwrap_or_else(|_| "60".into())
        .parse()
        .unwrap();
    let mut app = App::new();
    app.add_plugins(DecisionSchedulingPlugin)
        .init_resource::<Counts>()
        .add_systems(Update, process);
    let entities: Vec<_> = (0..count)
        .map(|_| app.world_mut().spawn_empty().id())
        .collect();
    {
        let mut queue = app.world_mut().resource_mut::<DecisionQueue>();
        for (index, entity) in entities.into_iter().enumerate() {
            queue.schedule_staggered(entity, 6, index as u64);
        }
    }
    for _ in 0..6 {
        app.update();
    }
    let mut times = Vec::with_capacity(samples);
    for _ in 0..samples {
        let start = Instant::now();
        app.update();
        times.push(start.elapsed().as_secs_f64() * 1000.0);
        assert!((count / 6..=count.div_ceil(6)).contains(&app.world().resource::<Counts>().0));
    }
    times.sort_by(f64::total_cmp);
    let p = |q: f64| {
        times[((samples as f64 * q).ceil() as usize)
            .saturating_sub(1)
            .min(samples - 1)]
    };
    println!("entities={count} interval=6 samples={samples} scheduler_only=true median_ms={:.3} p95_ms={:.3} p99_ms={:.3}", p(0.5), p(0.95), p(0.99));
}
