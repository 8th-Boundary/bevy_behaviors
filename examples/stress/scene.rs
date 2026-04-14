use bevy::prelude::*;
use bevy_behaviors::prelude::*;
use smallvec::SmallVec;

use super::behaviors::{Rotate, Scale, Tint, Translate};
use super::config::BenchConfig;
use super::stats::BenchStats;
use super::util::SplitMix64;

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
    BehaviorPlan,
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
    BehaviorPlan,
);

pub(crate) struct PreparedBenchSetup {
    translate_id: BehaviorId,
    rotate_id: BehaviorId,
    scale_id: BehaviorId,
    tint_id: BehaviorId,
    pub(crate) bundles: Vec<BenchBundle>,
}

pub(crate) struct PreparedPreloadedBenchSetup {
    translate_id: BehaviorId,
    rotate_id: BehaviorId,
    scale_id: BehaviorId,
    tint_id: BehaviorId,
    pub(crate) bundles: Vec<PreloadedBenchBundle>,
}

#[allow(dead_code)]
pub(crate) fn setup_bench(
    mut commands: Commands,
    mut registry: ResMut<BehaviorRegistry>,
    config: Res<BenchConfig>,
) {
    if let Err(error) = setup_bench_impl(&mut commands, &mut registry, &config, true) {
        panic!("failed to seed behaviors stress bench: {error}");
    }
}

#[allow(dead_code)]
pub(crate) fn setup_bench_world(world: &mut World) {
    let config = *world.resource::<BenchConfig>();
    let PreparedBenchSetup {
        translate_id,
        rotate_id,
        scale_id,
        tint_id,
        bundles,
    } = {
        let mut registry = world.resource_mut::<BehaviorRegistry>();
        match prepare_bench_setup(&mut registry, &config) {
            Ok(setup) => setup,
            Err(error) => panic!("failed to seed behaviors stress bench: {error}"),
        }
    };

    world.spawn_batch(bundles);

    println!(
        "registered behaviors: Translate={}, Rotate={}, Scale={}, Tint={}",
        translate_id, rotate_id, scale_id, tint_id
    );
    println!("spawned {} benchmark entities", config.entities);
}

#[allow(dead_code)]
pub(crate) fn setup_bench_preloaded(
    mut commands: Commands,
    mut registry: ResMut<BehaviorRegistry>,
    config: Res<BenchConfig>,
) {
    if let Err(error) = setup_bench_preloaded_impl(&mut commands, &mut registry, &config, true) {
        panic!("failed to seed behaviors stress bench: {error}");
    }
}

#[allow(dead_code)]
pub(crate) fn setup_bench_world_preloaded(world: &mut World) {
    let config = *world.resource::<BenchConfig>();
    let PreparedPreloadedBenchSetup {
        translate_id,
        rotate_id,
        scale_id,
        tint_id,
        bundles,
    } = {
        let mut registry = world.resource_mut::<BehaviorRegistry>();
        match prepare_preloaded_bench_setup(&mut registry, &config) {
            Ok(setup) => setup,
            Err(error) => panic!("failed to seed preloaded behaviors stress bench: {error}"),
        }
    };

    world.spawn_batch(bundles);

    println!(
        "registered behaviors: Translate={}, Rotate={}, Scale={}, Tint={}",
        translate_id, rotate_id, scale_id, tint_id
    );
    println!("spawned {} preloaded benchmark entities", config.entities);
}

fn setup_bench_impl(
    commands: &mut Commands,
    registry: &mut BehaviorRegistry,
    config: &BenchConfig,
    log: bool,
) -> Result<(), BehaviorError> {
    let PreparedBenchSetup {
        translate_id,
        rotate_id,
        scale_id,
        tint_id,
        bundles,
    } = prepare_bench_setup(registry, config)?;

    commands.spawn_batch(bundles);

    if log {
        println!(
            "registered behaviors: Translate={}, Rotate={}, Scale={}, Tint={}",
            translate_id, rotate_id, scale_id, tint_id
        );
        println!("spawned {} benchmark entities", config.entities);
    }

    Ok(())
}

fn setup_bench_preloaded_impl(
    commands: &mut Commands,
    registry: &mut BehaviorRegistry,
    config: &BenchConfig,
    log: bool,
) -> Result<(), BehaviorError> {
    let PreparedPreloadedBenchSetup {
        translate_id,
        rotate_id,
        scale_id,
        tint_id,
        bundles,
    } = prepare_preloaded_bench_setup(registry, config)?;

    commands.spawn_batch(bundles);

    if log {
        println!(
            "registered behaviors: Translate={}, Rotate={}, Scale={}, Tint={}",
            translate_id, rotate_id, scale_id, tint_id
        );
        println!("spawned {} preloaded benchmark entities", config.entities);
    }

    Ok(())
}

pub(crate) fn prepare_bench_setup(
    registry: &mut BehaviorRegistry,
    config: &BenchConfig,
) -> Result<PreparedBenchSetup, BehaviorError> {
    let translate_id = registry.register::<Translate>()?;
    let rotate_id = registry.register::<Rotate>()?;
    let scale_id = registry.register::<Scale>()?;
    let tint_id = registry.register::<Tint>()?;

    let mut bundles = Vec::with_capacity(config.entities);
    let mut phase_entries = SmallVec::<[BenchEntry; 4]>::new();

    for entity_index in 0..config.entities {
        let position = BenchPosition(Vec3::ZERO);
        let rotation = BenchRotation(Quat::IDENTITY);
        let scale = BenchScale(Vec3::splat(1.0));
        let color = BenchColor(Color::WHITE);
        let plan = build_plan(entity_index, config, registry, &mut phase_entries)?;
        let phase_index = if config.offset == 0 {
            0
        } else {
            entity_index.wrapping_mul(config.offset) % config.phases
        };

        let mut queue_plan = BehaviorPlan::new(plan);
        queue_plan.phase_index = phase_index;

        bundles.push((BenchEntity, position, rotation, scale, color, queue_plan));
    }

    Ok(PreparedBenchSetup {
        translate_id,
        rotate_id,
        scale_id,
        tint_id,
        bundles,
    })
}

pub(crate) fn prepare_preloaded_bench_setup(
    registry: &mut BehaviorRegistry,
    config: &BenchConfig,
) -> Result<PreparedPreloadedBenchSetup, BehaviorError> {
    let translate_id = registry.register::<Translate>()?;
    let rotate_id = registry.register::<Rotate>()?;
    let scale_id = registry.register::<Scale>()?;
    let tint_id = registry.register::<Tint>()?;

    let mut bundles = Vec::with_capacity(config.entities);
    let mut phase_entries = SmallVec::<[BenchEntry; 4]>::new();

    for entity_index in 0..config.entities {
        let position = BenchPosition(Vec3::ZERO);
        let rotation = BenchRotation(Quat::IDENTITY);
        let scale = BenchScale(Vec3::splat(1.0));
        let color = BenchColor(Color::WHITE);
        let plan = build_plan(entity_index, config, registry, &mut phase_entries)?;
        let phase_index = if config.offset == 0 {
            0
        } else {
            entity_index.wrapping_mul(config.offset) % config.phases
        };

        let mut queue_plan = BehaviorPlan::new(plan);
        queue_plan.phase_index = phase_index;

        bundles.push((
            BenchEntity,
            position,
            rotation,
            scale,
            color,
            inactive_translate(),
            inactive_rotate(),
            inactive_scale(),
            inactive_tint(),
            queue_plan,
        ));
    }

    Ok(PreparedPreloadedBenchSetup {
        translate_id,
        rotate_id,
        scale_id,
        tint_id,
        bundles,
    })
}

fn build_plan(
    entity_index: usize,
    config: &BenchConfig,
    registry: &BehaviorRegistry,
    phase_entries: &mut SmallVec<[BenchEntry; 4]>,
) -> Result<Plan, BehaviorError> {
    let mut plan = Plan::builder();

    for phase_index in 0..config.phases {
        fill_phase_entries(phase_entries, entity_index, phase_index, config);
        plan.phase(|phase| {
            for entry in phase_entries.drain(..) {
                match entry {
                    BenchEntry::Translate(value) => {
                        phase.add_with_registry(registry, value)?;
                    }
                    BenchEntry::Rotate(value) => {
                        phase.add_with_registry(registry, value)?;
                    }
                    BenchEntry::Scale(value) => {
                        phase.add_with_registry(registry, value)?;
                    }
                    BenchEntry::Tint(value) => {
                        phase.add_with_registry(registry, value)?;
                    }
                }
            }

            Ok(())
        })?;
    }

    plan.build()
}

fn fill_phase_entries(
    entries: &mut SmallVec<[BenchEntry; 4]>,
    entity_index: usize,
    phase_index: usize,
    config: &BenchConfig,
) {
    entries.clear();
    let mut rng = SplitMix64::new(seed_for(entity_index, phase_index));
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
            BenchKind::Translate => {
                BenchEntry::Translate(make_translate(entity_index, phase_index, slot, &mut rng))
            }
            BenchKind::Rotate => {
                BenchEntry::Rotate(make_rotate(entity_index, phase_index, slot, &mut rng))
            }
            BenchKind::Scale => {
                BenchEntry::Scale(make_scale(entity_index, phase_index, slot, &mut rng))
            }
            BenchKind::Tint => {
                BenchEntry::Tint(make_tint(entity_index, phase_index, slot, &mut rng))
            }
        });
    }
}

fn inactive_translate() -> Translate {
    Translate::new(Vec3::ZERO, Vec3::ZERO, 0.0)
}

fn inactive_rotate() -> Rotate {
    Rotate::new(Quat::IDENTITY, Quat::IDENTITY, 0.0)
}

fn inactive_scale() -> Scale {
    Scale::new(Vec3::splat(1.0), Vec3::splat(1.0), 0.0)
}

fn inactive_tint() -> Tint {
    Tint::new(Color::WHITE, Color::WHITE, 0.0)
}

fn make_translate(
    entity_index: usize,
    phase_index: usize,
    slot: usize,
    rng: &mut SplitMix64,
) -> Translate {
    let base = Vec3::new(
        entity_index as f32 * 0.015 + phase_index as f32 * 0.10,
        slot as f32 * 0.25,
        (entity_index % 17) as f32 * 0.03,
    );
    let delta = Vec3::new(
        rng.next_f32(-1.2, 1.4),
        rng.next_f32(-0.6, 0.8),
        rng.next_f32(-1.0, 1.0),
    );
    Translate::new(
        base,
        Vec3::new(base.x + delta.x, base.y + delta.y, base.z + delta.z),
        rng.next_f32(0.04, 0.12),
    )
}

fn make_rotate(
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

fn make_scale(entity_index: usize, phase_index: usize, slot: usize, rng: &mut SplitMix64) -> Scale {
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

fn make_tint(entity_index: usize, phase_index: usize, slot: usize, rng: &mut SplitMix64) -> Tint {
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

fn seed_for(entity_index: usize, phase_index: usize) -> u64 {
    ((entity_index as u64 + 1) << 32) ^ ((phase_index as u64 + 1) << 1) ^ 0x9E3779B97F4A7C15
}

pub(crate) fn restart_looping_plans(
    mut completed: ResMut<BehaviorPlanCompletionQueue>,
    mut work_queue: ResMut<BehaviorPlanWorkQueue>,
    mut plans: Query<(Entity, &mut BehaviorPlan), With<BenchEntity>>,
    mut stats: ResMut<BenchStats>,
) {
    let mut restarted = 0u64;

    for entity in completed.drain() {
        let Ok((entity, mut plan)) = plans.get_mut(entity) else {
            continue;
        };

        match plan.state {
            BehaviorPlanState::Success => {
                plan.reset_runtime();
                work_queue.enqueue(entity);
                restarted += 1;
            }
            BehaviorPlanState::Cancelled | BehaviorPlanState::Error => {
                panic!(
                    "benchmark plan on entity {entity:?} entered terminal failure state {state:?}",
                    state = plan.state
                );
            }
            _ => {}
        }
    }

    if restarted > 0 {
        stats.loops_completed += restarted;
        stats.loops_since_report += restarted;
    }
}
