use bevy::prelude::*;
use bevy_behaviors::prelude::*;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

use super::scene::DemoCube;
use super::util::{fmt_color, fmt_vec3, fmt_yaw_deg};

const LANE_TRANSLATE: [&str; 1] = ["basic.translate"];
const LANE_ROTATE: [&str; 1] = ["basic.rotate"];
const LANE_SCALE: [&str; 1] = ["basic.scale"];
const LANE_COLOR: [&str; 1] = ["basic.color"];
const EPSILON: f32 = 0.01;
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

    pub(crate) fn describe(&self) -> String {
        format!(
            "{:<8} {} -> {}  @ {:.2} u/s",
            self.status,
            fmt_vec3(self.start),
            fmt_vec3(self.end),
            self.speed
        )
    }
}

impl BehaviorDescribe for Translate {
    fn describe(&self) -> String {
        Translate::describe(self)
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

    pub(crate) fn describe(&self) -> String {
        format!(
            "{:<8} {} -> {}  @ {:.2} deg/s",
            self.status,
            fmt_yaw_deg(self.start),
            fmt_yaw_deg(self.end),
            self.speed
        )
    }
}

impl BehaviorDescribe for Rotate {
    fn describe(&self) -> String {
        Rotate::describe(self)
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

    pub(crate) fn describe(&self) -> String {
        format!(
            "{:<8} {} -> {}  @ {:.2} u/s",
            self.status,
            fmt_vec3(self.start),
            fmt_vec3(self.end),
            self.speed
        )
    }
}

impl BehaviorDescribe for Scale {
    fn describe(&self) -> String {
        Scale::describe(self)
    }
}

#[derive(Component, Clone, Debug, Serialize, Deserialize)]
#[behavior_component(lanes = LANE_COLOR)]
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

    pub(crate) fn describe(&self) -> String {
        format!(
            "{:<8} {} -> {}  @ {:.2} blend/s",
            self.status,
            fmt_color(self.start),
            fmt_color(self.end),
            self.speed
        )
    }
}

impl BehaviorDescribe for Tint {
    fn describe(&self) -> String {
        Tint::describe(self)
    }
}

pub(crate) fn translate_system(
    time: Res<Time>,
    mut commands: Commands,
    mut status_changes: Local<'_, StatusChanges>,
    mut query: Query<(Entity, &mut Transform, &mut Translate), With<DemoCube>>,
) {
    let delta = time.delta_secs();
    let id = Translate::id();
    status_changes.clear();

    for (entity, mut transform, mut translate) in &mut query {
        if !translate.status.is_active() {
            continue;
        }

        let previous = translate.status;
        let step = translate.speed * delta;
        let offset = translate.end - transform.translation;
        let distance = offset.length();
        if distance <= step || distance <= EPSILON {
            transform.translation = translate.end;
            translate.status = BehaviorStatus::Success;
        } else {
            transform.translation += offset.normalize() * step;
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
    time: Res<Time>,
    mut commands: Commands,
    mut status_changes: Local<'_, StatusChanges>,
    mut query: Query<(Entity, &mut Transform, &mut Rotate), With<DemoCube>>,
) {
    let delta = time.delta_secs();
    let id = Rotate::id();
    status_changes.clear();

    for (entity, mut transform, mut rotate) in &mut query {
        if !rotate.status.is_active() {
            continue;
        }

        let previous = rotate.status;
        let step = rotate.speed * delta;
        let angle = transform.rotation.angle_between(rotate.end);
        if angle <= step.to_radians() || angle <= EPSILON {
            transform.rotation = rotate.end;
            rotate.status = BehaviorStatus::Success;
        } else {
            let t = (step.to_radians() / angle).clamp(0.0, 1.0);
            transform.rotation = transform.rotation.slerp(rotate.end, t);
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
    time: Res<Time>,
    mut commands: Commands,
    mut status_changes: Local<'_, StatusChanges>,
    mut query: Query<(Entity, &mut Transform, &mut Scale), With<DemoCube>>,
) {
    let delta = time.delta_secs();
    let id = Scale::id();
    status_changes.clear();

    for (entity, mut transform, mut scale) in &mut query {
        if !scale.status.is_active() {
            continue;
        }

        let previous = scale.status;
        let step = scale.speed * delta;
        let offset = scale.end - transform.scale;
        let distance = offset.length();
        if distance <= step || distance <= EPSILON {
            transform.scale = scale.end;
            scale.status = BehaviorStatus::Success;
        } else {
            transform.scale += offset.normalize() * step;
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
    time: Res<Time>,
    mut commands: Commands,
    mut status_changes: Local<'_, StatusChanges>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut query: Query<(Entity, &MeshMaterial3d<StandardMaterial>, &mut Tint), With<DemoCube>>,
) {
    let delta = time.delta_secs();
    let id = Tint::id();
    status_changes.clear();

    for (entity, material_handle, mut tint) in &mut query {
        if !tint.status.is_active() {
            continue;
        }

        let previous = tint.status;
        let Some(material) = materials.get_mut(&material_handle.0) else {
            tint.status = BehaviorStatus::Error;
            if tint.status != previous {
                status_changes.push(BehaviorStatusChanged {
                    entity,
                    id,
                    new_status: tint.status,
                });
            }
            tint.status = BehaviorStatus::Inactive;
            continue;
        };

        let current = material.base_color.to_srgba();
        let target = tint.end.to_srgba();
        let step = (tint.speed * delta).clamp(0.0, 1.0);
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

        material.base_color = next;

        if error <= EPSILON {
            material.base_color = tint.end;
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
