#![allow(dead_code)]

use bevy::prelude::*;
use bevy_behaviors::prelude::*;
use smallvec::SmallVec;

use super::super::behaviors::{Rotate, Scale, Tint, Translate};
use super::super::config::BenchConfig;
use super::super::stats::BenchStats;
use super::super::util::SplitMix64;
use super::{inactive_rotate, inactive_scale, inactive_tint, inactive_translate, seed_for};

#[derive(Component)]
pub(crate) struct BenchEntity;

#[derive(Component, Clone, Debug)]
pub(crate) struct BenchPosition(pub Vec3);

#[derive(Component, Clone, Debug)]
pub(crate) struct BenchRotation(pub Quat);

#[derive(Component, Clone, Debug)]
pub(crate) struct BenchScale(pub Vec3);

#[derive(Component, Clone, Debug)]
pub(crate) struct BenchColor(pub Color);

#[derive(Clone, Copy)]
enum BenchKind {
    Translate,
    Rotate,
    Scale,
    Tint,
}

#[derive(Clone)]
enum BenchEntry {
    Translate(Translate),
    Rotate(Rotate),
    Scale(Scale),
    Tint(Tint),
}

type BenchBundle = (
    BenchEntity,
    BenchPosition,
    BenchRotation,
    BenchScale,
    BenchColor,
    Plan,
);

type PreloadedBenchBundle = (
    BenchEntity,
    BenchPosition,
    BenchRotation,
    BenchScale,
    BenchColor,
    Translate,
    Rotate,
    Scale,
    Tint,
    Plan,
);

pub(crate) struct PreparedBenchSetup {
    pub(crate) bundles: Vec<BenchBundle>,
}

pub(crate) struct PreparedPreloadedBenchSetup {
    pub(crate) bundles: Vec<PreloadedBenchBundle>,
}

#[allow(dead_code)]
pub(crate) fn setup_bench(mut commands: Commands, config: Res<BenchConfig>) {
    if let Err(error) = setup_bench_impl(&mut commands, &config, true) {
        panic!("failed to seed behaviors stress bench: {error}");
    }
}

#[allow(dead_code)]
pub(crate) fn setup_bench_world(world: &mut World) {
    let config = *world.resource::<BenchConfig>();
    let PreparedBenchSetup { bundles } = match prepare_bench_setup(&config) {
        Ok(setup) => setup,
        Err(error) => panic!("failed to seed behaviors stress bench: {error}"),
    };

    world.spawn_batch(bundles);
    println!("spawned {} benchmark entities", config.entities);
}

#[allow(dead_code)]
pub(crate) fn setup_bench_preloaded(mut commands: Commands, config: Res<BenchConfig>) {
    if let Err(error) = setup_bench_preloaded_impl(&mut commands, &config, true) {
        panic!("failed to seed behaviors stress bench: {error}");
    }
}

#[allow(dead_code)]
pub(crate) fn setup_bench_world_preloaded(world: &mut World) {
    let config = *world.resource::<BenchConfig>();
    let PreparedPreloadedBenchSetup { bundles } = match prepare_preloaded_bench_setup(&config) {
        Ok(setup) => setup,
        Err(error) => panic!("failed to seed preloaded behaviors stress bench: {error}"),
    };

    world.spawn_batch(bundles);
    println!("spawned {} preloaded benchmark entities", config.entities);
}

fn setup_bench_impl(
    commands: &mut Commands,
    config: &BenchConfig,
    log: bool,
) -> Result<(), BehaviorError> {
    let PreparedBenchSetup { bundles } = prepare_bench_setup(config)?;
    commands.spawn_batch(bundles);

    if log {
        println!("spawned {} benchmark entities", config.entities);
    }

    Ok(())
}

fn setup_bench_preloaded_impl(
    commands: &mut Commands,
    config: &BenchConfig,
    log: bool,
) -> Result<(), BehaviorError> {
    let PreparedPreloadedBenchSetup { bundles } = prepare_preloaded_bench_setup(config)?;
    commands.spawn_batch(bundles);

    if log {
        println!("spawned {} preloaded benchmark entities", config.entities);
    }

    Ok(())
}

pub(crate) fn prepare_bench_setup(
    config: &BenchConfig,
) -> Result<PreparedBenchSetup, BehaviorError> {
    let mut bundles = Vec::with_capacity(config.entities);

    for entity_index in 0..config.entities {
        let plan = build_bench_plan(entity_index, config)?;
        bundles.push((
            BenchEntity,
            BenchPosition(Vec3::ZERO),
            BenchRotation(Quat::IDENTITY),
            BenchScale(Vec3::splat(1.0)),
            BenchColor(Color::WHITE),
            plan,
        ));
    }

    Ok(PreparedBenchSetup { bundles })
}

pub(crate) fn prepare_preloaded_bench_setup(
    config: &BenchConfig,
) -> Result<PreparedPreloadedBenchSetup, BehaviorError> {
    let mut bundles = Vec::with_capacity(config.entities);

    for entity_index in 0..config.entities {
        let plan = build_bench_plan(entity_index, config)?;
        let position = BenchPosition(Vec3::ZERO);
        let rotation = BenchRotation(Quat::IDENTITY);
        let scale = BenchScale(Vec3::splat(1.0));
        let color = BenchColor(Color::WHITE);

        bundles.push((
            BenchEntity,
            position,
            rotation,
            scale,
            color,
            inactive_translate(Vec3::ZERO),
            inactive_rotate(),
            inactive_scale(),
            inactive_tint(Color::WHITE),
            plan,
        ));
    }

    Ok(PreparedPreloadedBenchSetup { bundles })
}

fn build_bench_plan(entity_index: usize, config: &BenchConfig) -> Result<Plan, BehaviorError> {
    let mut builder = PlanBuilder::new()
        .with_phase_capacity(config.phases)
        .with_behavior_capacity(config.phases * 4)
        .with_data_capacity(config.phases * 128);
    let mut phase_entries = SmallVec::<[BenchEntry; 4]>::new();

    for phase_index in 0..config.phases {
        fill_bench_phase_entries(&mut phase_entries, entity_index, phase_index, config);

        builder.begin_phase()?;
        for entry in phase_entries.drain(..) {
            match entry {
                BenchEntry::Translate(value) => {
                    builder.push_behavior(&value)?;
                }
                BenchEntry::Rotate(value) => {
                    builder.push_behavior(&value)?;
                }
                BenchEntry::Scale(value) => {
                    builder.push_behavior(&value)?;
                }
                BenchEntry::Tint(value) => {
                    builder.push_behavior(&value)?;
                }
            }
        }
        builder.end_phase()?;
    }

    builder.build()
}

fn fill_bench_phase_entries(
    entries: &mut SmallVec<[BenchEntry; 4]>,
    entity_index: usize,
    phase_index: usize,
    config: &BenchConfig,
) {
    entries.clear();

    let mut rng = SplitMix64::new(seed_for(entity_index, phase_index, 0));
    let mut kinds = [
        BenchKind::Translate,
        BenchKind::Rotate,
        BenchKind::Scale,
        BenchKind::Tint,
    ];
    rng.shuffle(&mut kinds);

    let span = config.max_behaviors.saturating_sub(config.min_behaviors);
    let count = if span == 0 {
        config.min_behaviors
    } else {
        config.min_behaviors + rng.next_usize(span + 1)
    }
    .min(kinds.len());

    for (slot, kind) in kinds.into_iter().take(count).enumerate() {
        entries.push(match kind {
            BenchKind::Translate => BenchEntry::Translate(make_bench_translate(
                entity_index,
                phase_index,
                slot,
                &mut rng,
            )),
            BenchKind::Rotate => {
                BenchEntry::Rotate(make_bench_rotate(entity_index, phase_index, slot, &mut rng))
            }
            BenchKind::Scale => {
                BenchEntry::Scale(make_bench_scale(entity_index, phase_index, slot, &mut rng))
            }
            BenchKind::Tint => {
                BenchEntry::Tint(make_bench_tint(entity_index, phase_index, slot, &mut rng))
            }
        });
    }
}

fn make_bench_translate(
    entity_index: usize,
    phase_index: usize,
    _slot: usize,
    rng: &mut SplitMix64,
) -> Translate {
    let base = Vec3::new(
        entity_index as f32 * 0.015 + phase_index as f32 * 0.10,
        0.0,
        (entity_index % 17) as f32 * 0.03,
    );
    let delta = Vec3::new(rng.next_f32(-1.2, 1.4), 0.0, rng.next_f32(-1.0, 1.0));
    Translate::new(
        base,
        Vec3::new(base.x + delta.x, base.y + delta.y, base.z + delta.z),
        rng.next_f32(0.04, 0.12),
    )
}

fn make_bench_rotate(
    entity_index: usize,
    phase_index: usize,
    slot: usize,
    rng: &mut SplitMix64,
) -> Rotate {
    let start_yaw = entity_index as f32 * 2.5 + phase_index as f32 * 9.0 + slot as f32 * 17.5;
    let delta_yaw = rng.next_f32(40.0, 180.0);
    Rotate::new(
        Quat::from_rotation_y(start_yaw.to_radians()),
        Quat::from_rotation_y((start_yaw + delta_yaw).to_radians()),
        rng.next_f32(4.0, 12.0),
    )
}

fn make_bench_scale(
    entity_index: usize,
    phase_index: usize,
    slot: usize,
    rng: &mut SplitMix64,
) -> Scale {
    let base = Vec3::splat(1.0 + (entity_index % 11) as f32 * 0.02 + phase_index as f32 * 0.01);
    let delta = Vec3::new(
        rng.next_f32(-0.20, 0.30) + slot as f32 * 0.03,
        rng.next_f32(-0.20, 0.30),
        rng.next_f32(-0.20, 0.30),
    );
    let end = Vec3::new(base.x + delta.x, base.y + delta.y, base.z + delta.z);
    let end = Vec3::new(end.x.max(0.2), end.y.max(0.2), end.z.max(0.2));
    Scale::new(base, end, rng.next_f32(0.01, 0.05))
}

fn make_bench_tint(
    entity_index: usize,
    phase_index: usize,
    slot: usize,
    rng: &mut SplitMix64,
) -> Tint {
    let warm = (entity_index as f32 * 0.013 + phase_index as f32 * 0.05 + slot as f32 * 0.09)
        .sin()
        .abs();
    let start = Color::srgb(
        0.15 + warm * 0.55,
        0.20 + rng.next_f32(0.0, 0.6),
        0.25 + rng.next_f32(0.0, 0.6),
    );
    let end = Color::srgb(
        rng.next_f32(0.1, 1.0),
        rng.next_f32(0.1, 1.0),
        rng.next_f32(0.1, 1.0),
    );
    Tint::new(start, end, rng.next_f32(0.08, 0.25))
}

#[allow(clippy::type_complexity)]
pub(crate) fn restart_looping_plans(
    mut completed: ResMut<PlanCompletionQueue>,
    mut work_queue: ResMut<PlanWorkQueue>,
    mut plans: Query<
        (
            Entity,
            &mut Plan,
            &mut BenchPosition,
            &mut BenchRotation,
            &mut BenchScale,
            &mut BenchColor,
        ),
        With<BenchEntity>,
    >,
    mut stats: ResMut<BenchStats>,
) {
    let mut restarted = 0u64;

    for entity in completed.drain() {
        let Ok((entity, mut plan, mut position, mut rotation, mut scale, mut color)) =
            plans.get_mut(entity)
        else {
            continue;
        };

        if plan.state().is_terminal() && plan.state() != PlanState::Success {
            panic!(
                "benchmark plan on entity {entity:?} entered terminal failure state {state:?}",
                state = plan.state()
            );
        }

        if plan.state() != PlanState::Success {
            continue;
        }

        position.0 = Vec3::ZERO;
        rotation.0 = Quat::IDENTITY;
        scale.0 = Vec3::splat(1.0);
        color.0 = Color::WHITE;
        plan.reset_runtime()
            .expect("completed plans must be resettable");
        work_queue.enqueue(entity);
        restarted += 1;
    }

    if restarted > 0 {
        stats.loops_completed += restarted;
        stats.loops_since_report += restarted;
    }
}
