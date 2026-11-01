//! Run with `cargo run -p bevy_behaviors --example staggered`.
use bevy_app::{App, Update};
use bevy_behaviors::prelude::*;
use bevy_ecs::prelude::*;

#[derive(Component, Default)]
struct Agent {
    decisions: u32,
}

fn decide(mut pending: ResMut<DecisionQueue>, mut agents: Query<&mut Agent>) {
    // Urgent changes bypass the ordinary per-frame budget.
    while let Some(entity) = pending.pop_urgent() {
        if let Ok(mut agent) = agents.get_mut(entity) {
            agent.decisions += 1;
            pending.schedule_after(entity, 6);
        }
    }
    for _ in 0..20 {
        let Some(entity) = pending.pop_ready() else {
            break;
        };
        if let Ok(mut agent) = agents.get_mut(entity) {
            agent.decisions += 1;
            pending.schedule_after(entity, 6);
        }
    }
}

fn main() {
    let mut app = App::new();
    app.add_plugins(DecisionSchedulingPlugin)
        .add_systems(Update, decide);
    let agents: Vec<_> = (0..100)
        .map(|_| app.world_mut().spawn(Agent::default()).id())
        .collect();
    {
        let mut queue = app.world_mut().resource_mut::<DecisionQueue>();
        for (key, &entity) in agents.iter().enumerate() {
            queue.schedule_staggered(entity, 6, key as u64);
        }
        // A relevant event can wake an agent immediately and supersede its timer.
        queue.wake_urgent(agents[0]);
    }
    for _ in 0..12 {
        app.update();
    }
    let decisions: u32 = agents
        .into_iter()
        .map(|entity| app.world().get::<Agent>(entity).unwrap().decisions)
        .sum();
    println!("made {decisions} decisions across 100 agents");
}
