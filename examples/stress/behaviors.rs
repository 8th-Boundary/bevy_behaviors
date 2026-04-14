use bevy::prelude::*;
use bevy_behaviors::prelude::*;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

use super::scene::{BenchColor, BenchEntity, BenchPosition, BenchRotation, BenchScale};

const LANE_TRANSLATE: [&str; 1] = ["stress.translate"];
const LANE_ROTATE: [&str; 1] = ["stress.rotate"];
const LANE_SCALE: [&str; 1] = ["stress.scale"];
const LANE_TINT: [&str; 1] = ["stress.tint"];
const EPSILON: f32 = 0.0001;
type StatusChanges = SmallVec<[BehaviorStatusChanged; 16]>;

fn flush_status_changes(commands: &mut Commands<'_, '_>, status_changes: &mut StatusChanges) {
    if !status_changes.is_empty() {
        commands.queue(BehaviorStatusBatch(std::mem::take(status_changes)));
    }
}

#[derive(Component, Clone, Debug, Serialize, Deserialize, Behavior)]
#[behavior(lanes = LANE_TRANSLATE)]
pub(crate) struct Translate {
    start: Vec3,
    end: Vec3,
    speed: f32,
    status: BehaviorStatus,
}

impl Translate {
    pub(crate) fn new(start: Vec3, end: Vec3, speed: f32) -> Self {
        Self {
            start,
            end,
            speed,
            status: BehaviorStatus::Inactive,
        }
    }
}

#[derive(Component, Clone, Debug, Serialize, Deserialize, Behavior)]
#[behavior(lanes = LANE_ROTATE)]
pub(crate) struct Rotate {
    start: Quat,
    end: Quat,
    speed: f32,
    status: BehaviorStatus,
}

impl Rotate {
    pub(crate) fn new(start: Quat, end: Quat, speed: f32) -> Self {
        Self {
            start,
            end,
            speed,
            status: BehaviorStatus::Inactive,
        }
    }
}

#[derive(Component, Clone, Debug, Serialize, Deserialize, Behavior)]
#[behavior(lanes = LANE_SCALE)]
pub(crate) struct Scale {
    start: Vec3,
    end: Vec3,
    speed: f32,
    status: BehaviorStatus,
}

impl Scale {
    pub(crate) fn new(start: Vec3, end: Vec3, speed: f32) -> Self {
        Self {
            start,
            end,
            speed,
            status: BehaviorStatus::Inactive,
        }
    }
}

#[derive(Component, Clone, Debug, Serialize, Deserialize, Behavior)]
#[behavior(lanes = LANE_TINT)]
pub(crate) struct Tint {
    start: Color,
    end: Color,
    speed: f32,
    status: BehaviorStatus,
}

impl Tint {
    pub(crate) fn new(start: Color, end: Color, speed: f32) -> Self {
        Self {
            start,
            end,
            speed,
            status: BehaviorStatus::Inactive,
        }
    }
}

pub(crate) fn translate_system(
    mut commands: Commands,
    mut status_changes: Local<'_, StatusChanges>,
    mut query: Query<(Entity, &mut BenchPosition, &mut Translate), With<BenchEntity>>,
) {
    let id = Translate::id();
    status_changes.clear();

    for (entity, mut position, mut translate) in &mut query {
        if !translate.status.is_active() {
            continue;
        }

        let previous = translate.status;

        let step = translate.speed.max(0.0);
        let offset = translate.end - position.0;
        let distance = offset.length();
        if distance <= step || distance <= EPSILON {
            position.0 = translate.end;
            translate.status = BehaviorStatus::Success;
        } else {
            position.0 += offset.normalize() * step;
        }

        if translate.status != previous {
            status_changes.push(BehaviorStatusChanged {
                entity,
                id,
                new_status: translate.status,
            });
        }

        if translate.status.is_terminal() {
            translate.status = BehaviorStatus::Inactive;
        }
    }

    flush_status_changes(&mut commands, &mut status_changes);
}

pub(crate) fn rotate_system(
    mut commands: Commands,
    mut status_changes: Local<'_, StatusChanges>,
    mut query: Query<(Entity, &mut BenchRotation, &mut Rotate), With<BenchEntity>>,
) {
    let id = Rotate::id();
    status_changes.clear();

    for (entity, mut rotation, mut rotate) in &mut query {
        if !rotate.status.is_active() {
            continue;
        }

        let previous = rotate.status;

        let step = rotate.speed.max(0.0).to_radians();
        let angle = rotation.0.angle_between(rotate.end);
        if angle <= step || angle <= EPSILON {
            rotation.0 = rotate.end;
            rotate.status = BehaviorStatus::Success;
        } else {
            let t = (step / angle).clamp(0.0, 1.0);
            rotation.0 = rotation.0.slerp(rotate.end, t);
        }

        if rotate.status != previous {
            status_changes.push(BehaviorStatusChanged {
                entity,
                id,
                new_status: rotate.status,
            });
        }

        if rotate.status.is_terminal() {
            rotate.status = BehaviorStatus::Inactive;
        }
    }

    flush_status_changes(&mut commands, &mut status_changes);
}

pub(crate) fn scale_system(
    mut commands: Commands,
    mut status_changes: Local<'_, StatusChanges>,
    mut query: Query<(Entity, &mut BenchScale, &mut Scale), With<BenchEntity>>,
) {
    let id = Scale::id();
    status_changes.clear();

    for (entity, mut scale_value, mut scale) in &mut query {
        if !scale.status.is_active() {
            continue;
        }

        let previous = scale.status;

        let step = scale.speed.max(0.0);
        let offset = scale.end - scale_value.0;
        let distance = offset.length();
        if distance <= step || distance <= EPSILON {
            scale_value.0 = scale.end;
            scale.status = BehaviorStatus::Success;
        } else {
            scale_value.0 += offset.normalize() * step;
        }

        if scale.status != previous {
            status_changes.push(BehaviorStatusChanged {
                entity,
                id,
                new_status: scale.status,
            });
        }

        if scale.status.is_terminal() {
            scale.status = BehaviorStatus::Inactive;
        }
    }

    flush_status_changes(&mut commands, &mut status_changes);
}

pub(crate) fn tint_system(
    mut commands: Commands,
    mut status_changes: Local<'_, StatusChanges>,
    mut query: Query<(Entity, &mut BenchColor, &mut Tint), With<BenchEntity>>,
) {
    let id = Tint::id();
    status_changes.clear();

    for (entity, mut color, mut tint) in &mut query {
        if !tint.status.is_active() {
            continue;
        }

        let previous = tint.status;

        let current = color.0.to_srgba();
        let target = tint.end.to_srgba();
        let step = tint.speed.clamp(0.0, 1.0);
        let next = Color::srgba(
            current.red + (target.red - current.red) * step,
            current.green + (target.green - current.green) * step,
            current.blue + (target.blue - current.blue) * step,
            current.alpha + (target.alpha - current.alpha) * step,
        );

        let next_srgba = next.to_srgba();
        let error = (next_srgba.red - target.red).abs()
            + (next_srgba.green - target.green).abs()
            + (next_srgba.blue - target.blue).abs()
            + (next_srgba.alpha - target.alpha).abs();

        color.0 = next;

        if error <= EPSILON {
            color.0 = tint.end;
            tint.status = BehaviorStatus::Success;
        }

        if tint.status != previous {
            status_changes.push(BehaviorStatusChanged {
                entity,
                id,
                new_status: tint.status,
            });
        }

        if tint.status.is_terminal() {
            tint.status = BehaviorStatus::Inactive;
        }
    }

    flush_status_changes(&mut commands, &mut status_changes);
}
