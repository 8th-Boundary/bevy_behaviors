//! Activation of resident three-behavior phases, typed versus world fallback.
use bevy_app::App;
use bevy_behaviors::prelude::*;
use bevy_ecs::prelude::*;
use criterion::{black_box, BatchSize, Criterion};
use std::time::Duration;

macro_rules! action {
    ($name:ident, $kind:literal) => {
        #[derive(Component, Behavior)]
        #[semantic(kind = $kind)]
        struct $name {
            value: u32,
            #[behavior_state]
            state: BehaviorState,
        }
    };
}
action!(First, "TripleBenchFirst");
action!(Second, "TripleBenchSecond");
action!(Third, "TripleBenchThird");

fn setup(count: usize, typed: bool) -> App {
    let mut builder = PlanBuilder::new();
    builder
        .begin_phase()
        .unwrap()
        .push_behavior(&First {
            value: 1,
            state: BehaviorState::Inactive,
        })
        .unwrap()
        .push_behavior(&Second {
            value: 2,
            state: BehaviorState::Inactive,
        })
        .unwrap()
        .push_behavior(&Third {
            value: 3,
            state: BehaviorState::Inactive,
        })
        .unwrap()
        .end_phase()
        .unwrap();
    let template = builder.build().unwrap();
    let mut app = App::new();
    app.add_plugins(BehaviorsPlugin)
        .register_semantic_behavior::<First>()
        .register_semantic_behavior::<Second>()
        .register_semantic_behavior::<Third>();
    if typed {
        app.register_behavior_triple::<First, Second, Third>();
    }
    app.world_mut().spawn_batch((0..count).map(|_| {
        (
            template.clone(),
            First {
                value: 0,
                state: BehaviorState::Inactive,
            },
            Second {
                value: 0,
                state: BehaviorState::Inactive,
            },
            Third {
                value: 0,
                state: BehaviorState::Inactive,
            },
        )
    }));
    app
}

fn main() {
    let count: usize = std::env::var("BEHAVIORS_BENCH_ENTITIES")
        .unwrap_or_else(|_| "100000".into())
        .parse()
        .unwrap();
    let typed = std::env::var_os("BEHAVIORS_BENCH_TYPED_TRIPLE").is_some();
    let mut validation = setup(count, typed);
    validation.update();
    let mut query = validation
        .world_mut()
        .query::<(&Plan, &First, &Second, &Third)>();
    assert_eq!(
        query
            .iter(validation.world())
            .filter(|(p, a, b, c)| p.state() == PlanState::Running
                && a.state == BehaviorState::Start
                && b.state == BehaviorState::Start
                && c.state == BehaviorState::Start)
            .count(),
        count
    );
    drop(validation);
    println!("entities={count} width=3 behavior_types=3 typed={typed} resident=true semantic_prewarm=true gameplay=false");
    let mut c = Criterion::default()
        .warm_up_time(Duration::from_millis(500))
        .measurement_time(Duration::from_secs(2))
        .sample_size(10)
        .without_plots();
    if let Ok(name) = std::env::var("BEHAVIORS_BENCH_SAVE_BASELINE") {
        c = c.save_baseline(name);
    }
    if let Ok(name) = std::env::var("BEHAVIORS_BENCH_COMPARE_BASELINE") {
        c = c.retain_baseline(name, true);
    }
    c.bench_function("triple_activation", |b| {
        b.iter_batched_ref(
            || setup(count, typed),
            |app| {
                app.update();
                black_box(app.world());
            },
            BatchSize::LargeInput,
        )
    });
    c.final_summary();
}
