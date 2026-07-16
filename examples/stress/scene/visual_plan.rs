use bevy::prelude::*;
use bevy_behaviors::prelude::*;
use smallvec::SmallVec;

use super::super::behaviors::{Rotate, Scale, Tint, Translate};
use super::super::util::SplitMix64;
use super::seed_for;

#[derive(Clone, Copy, Debug)]
pub(super) struct VisualPhaseState {
    translation: Vec3,
    rotation: Quat,
    scale: Vec3,
    tint: Color,
}

impl VisualPhaseState {
    #[inline]
    pub(super) fn new(translation: Vec3, rotation: Quat, scale: Vec3, tint: Color) -> Self {
        Self {
            translation,
            rotation,
            scale,
            tint,
        }
    }
}

#[derive(Clone, Copy)]
enum VisualKind {
    Rotate,
    Scale,
    Tint,
}

#[derive(Clone)]
enum VisualEntry {
    Translate(Translate),
    Rotate(Rotate),
    Scale(Scale),
    Tint(Tint),
}

pub(super) fn build_visual_plan(
    entity_index: usize,
    mut state: VisualPhaseState,
    base_color: Color,
    generation: u64,
) -> Result<Plan, BehaviorError> {
    let mut rng = SplitMix64::new(seed_for(entity_index, 0, generation));
    let phase_count = 4 + rng.next_usize(3);
    let mut builder = PlanBuilder::new()
        .with_phase_capacity(phase_count)
        .with_behavior_capacity(phase_count * 4)
        .with_data_capacity(phase_count * 256);
    let mut phase_entries = SmallVec::<[VisualEntry; 4]>::new();

    for phase_index in 0..phase_count {
        fill_visual_phase_entries(
            &mut phase_entries,
            entity_index,
            phase_index,
            &mut state,
            base_color,
            generation,
        );

        builder.begin_phase()?;
        for entry in phase_entries.drain(..) {
            match entry {
                VisualEntry::Translate(value) => {
                    builder.push_behavior(&value)?;
                }
                VisualEntry::Rotate(value) => {
                    builder.push_behavior(&value)?;
                }
                VisualEntry::Scale(value) => {
                    builder.push_behavior(&value)?;
                }
                VisualEntry::Tint(value) => {
                    builder.push_behavior(&value)?;
                }
            }
        }
        builder.end_phase()?;
    }

    builder.build()
}

fn fill_visual_phase_entries(
    entries: &mut SmallVec<[VisualEntry; 4]>,
    entity_index: usize,
    phase_index: usize,
    state: &mut VisualPhaseState,
    base_color: Color,
    generation: u64,
) {
    entries.clear();

    let mut rng = SplitMix64::new(seed_for(entity_index, phase_index, generation));
    let phase_duration = rng.next_f32(1.5, 3.0);
    let mut kinds = [VisualKind::Rotate, VisualKind::Scale, VisualKind::Tint];
    rng.shuffle(&mut kinds);

    let phase_origin = state.translation;
    let movement_target = random_visual_target(entity_index, phase_index, phase_origin, &mut rng);
    entries.push(VisualEntry::Translate(make_visual_translate(
        state.translation,
        movement_target,
        phase_duration,
    )));
    state.translation = movement_target;

    let extra_count = rng.next_usize(kinds.len() + 1);
    for (slot, kind) in kinds.into_iter().take(extra_count).enumerate() {
        entries.push(match kind {
            VisualKind::Rotate => {
                let (entry, next) = make_visual_rotate(
                    phase_origin,
                    movement_target,
                    state.rotation,
                    phase_duration,
                    &mut rng,
                );
                state.rotation = next;
                VisualEntry::Rotate(entry)
            }
            VisualKind::Scale => {
                let (entry, next) = make_visual_scale(state.scale, phase_duration, &mut rng);
                state.scale = next;
                VisualEntry::Scale(entry)
            }
            VisualKind::Tint => {
                let (entry, next) = make_visual_tint(
                    entity_index,
                    phase_index,
                    slot,
                    state.tint,
                    base_color,
                    phase_duration,
                    &mut rng,
                );
                state.tint = next;
                VisualEntry::Tint(entry)
            }
        });
    }
}

fn make_visual_translate(start: Vec3, end: Vec3, duration: f32) -> Translate {
    Translate::new(start, end, rate_for_duration(start.distance(end), duration))
}

fn make_visual_rotate(
    origin: Vec3,
    target: Vec3,
    start: Quat,
    duration: f32,
    rng: &mut SplitMix64,
) -> (Rotate, Quat) {
    let end = rotation_towards_point(origin, target, start)
        * Quat::from_rotation_x(rng.next_f32(-14.0, 14.0).to_radians())
        * Quat::from_rotation_z(rng.next_f32(-14.0, 14.0).to_radians());
    let speed = rate_for_duration(start.angle_between(end).to_degrees(), duration);
    (Rotate::new(start, end, speed), end)
}

fn make_visual_scale(start: Vec3, duration: f32, rng: &mut SplitMix64) -> (Scale, Vec3) {
    let x_factor = 1.0 + signed_offset(rng, 0.10, 0.22);
    let y_factor = 1.0 + signed_offset(rng, 0.10, 0.22);
    let z_factor = 1.0 + signed_offset(rng, 0.10, 0.22);
    let target = Vec3::new(
        (start.x * x_factor).clamp(0.45, 1.85),
        (start.y * y_factor).clamp(0.45, 1.85),
        (start.z * z_factor).clamp(0.45, 1.85),
    );
    let speed = rate_for_duration(start.distance(target), duration);
    (Scale::new(start, target, speed), target)
}

fn make_visual_tint(
    entity_index: usize,
    phase_index: usize,
    slot: usize,
    start: Color,
    base_color: Color,
    duration: f32,
    rng: &mut SplitMix64,
) -> (Tint, Color) {
    let base = base_color.to_srgba();
    let random = Color::srgba(
        rng.next_f32(0.08, 1.00),
        rng.next_f32(0.08, 1.00),
        rng.next_f32(0.08, 1.00),
        1.0,
    )
    .to_srgba();
    let random_mix = rng.next_f32(0.55, 0.92);
    let base_mix = 1.0 - random_mix;
    let end = Color::srgba(
        (base.red * base_mix
            + random.red * random_mix
            + rng.next_f32(-0.06, 0.06)
            + (entity_index % 7) as f32 * 0.003)
            .clamp(0.06, 0.98),
        (base.green * base_mix
            + random.green * random_mix
            + rng.next_f32(-0.06, 0.06)
            + phase_index as f32 * 0.003)
            .clamp(0.06, 0.98),
        (base.blue * base_mix
            + random.blue * random_mix
            + rng.next_f32(-0.06, 0.06)
            + slot as f32 * 0.004)
            .clamp(0.06, 0.98),
        1.0,
    );
    (Tint::new(start, end, duration), end)
}

#[inline]
fn rate_for_duration(distance: f32, duration: f32) -> f32 {
    distance / duration.max(f32::EPSILON)
}

fn random_visual_target(
    entity_index: usize,
    phase_index: usize,
    start: Vec3,
    rng: &mut SplitMix64,
) -> Vec3 {
    let distance =
        rng.next_f32(4.0, 10.5) + (entity_index % 13) as f32 * 0.08 + phase_index as f32 * 0.22;

    start + random_direction(rng) * distance
}

fn rotation_towards_point(origin: Vec3, target: Vec3, fallback: Quat) -> Quat {
    let offset = target - origin;
    let horizontal = Vec2::new(offset.x, offset.z);

    if horizontal.length_squared() <= 0.0001 {
        return fallback;
    }

    Quat::from_rotation_y(horizontal.x.atan2(horizontal.y))
}

fn random_direction(rng: &mut SplitMix64) -> Vec3 {
    let mut direction = Vec3::new(rng.next_f32(-1.0, 1.0), 0.0, rng.next_f32(-1.0, 1.0));

    if direction.length_squared() < 0.0001 {
        direction = Vec3::new(1.0, 0.0, 0.0);
    }

    direction.normalize()
}

fn signed_offset(rng: &mut SplitMix64, min: f32, max: f32) -> f32 {
    let value = rng.next_f32(min, max);
    if rng.next_u64() & 1 == 0 {
        -value
    } else {
        value
    }
}
