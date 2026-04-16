use bevy::prelude::*;
use bevy_behaviors::prelude::*;
use bevy_behaviors_derive::Behavior;
use smallvec::SmallVec;
use std::any::TypeId;

use super::scene::DemoCube;
use super::util::{fmt_color, fmt_vec3, fmt_yaw_deg};

const EPSILON: f32 = 0.01;
type Transitions = SmallVec<[BehaviorTransition; 16]>;

fn flush_transitions(commands: &mut Commands<'_, '_>, transitions: &mut Transitions) {
    if !transitions.is_empty() {
        commands.queue(BehaviorTransitionBatch(std::mem::take(transitions)));
    }
}

fn record_transition(
    transitions: &mut Transitions,
    entity: Entity,
    type_id: TypeId,
    from: BehaviorState,
    to: BehaviorState,
) {
    if from != to {
        transitions.push(BehaviorTransition::new(entity, type_id, from, to));
    }
}

#[derive(Component, Clone, Debug, Behavior)]
#[behavior_policy = "state_based"]
pub(crate) struct Translate {
    start: Vec3,
    end: Vec3,
    speed: f32,
    #[behavior_state]
    state: BehaviorState,
}

impl Translate {
    pub(crate) fn new(start: Vec3, end: Vec3, speed: f32) -> Self {
        Self {
            start,
            end,
            speed,
            state: BehaviorState::Inactive,
        }
    }

    pub(crate) fn describe(&self) -> String {
        format!(
            "{:<8} {} -> {}  @ {:.2} u/s",
            self.state,
            fmt_vec3(self.start),
            fmt_vec3(self.end),
            self.speed
        )
    }
}

impl BehaviorDescribe for Translate {
    fn describe(&self) -> String {
        Self::describe(self)
    }
}

#[derive(Component, Clone, Debug, Behavior)]
#[behavior_policy = "state_based"]
pub(crate) struct Rotate {
    start: Quat,
    end: Quat,
    speed: f32,
    #[behavior_state]
    state: BehaviorState,
}

impl Rotate {
    pub(crate) fn new(start: Quat, end: Quat, speed: f32) -> Self {
        Self {
            start,
            end,
            speed,
            state: BehaviorState::Inactive,
        }
    }

    pub(crate) fn describe(&self) -> String {
        format!(
            "{:<8} {} -> {}  @ {:.2} deg/s",
            self.state,
            fmt_yaw_deg(self.start),
            fmt_yaw_deg(self.end),
            self.speed
        )
    }
}

impl BehaviorDescribe for Rotate {
    fn describe(&self) -> String {
        Self::describe(self)
    }
}

#[derive(Component, Clone, Debug, Behavior)]
#[behavior_policy = "state_based"]
pub(crate) struct Scale {
    start: Vec3,
    end: Vec3,
    speed: f32,
    #[behavior_state]
    state: BehaviorState,
}

impl Scale {
    pub(crate) fn new(start: Vec3, end: Vec3, speed: f32) -> Self {
        Self {
            start,
            end,
            speed,
            state: BehaviorState::Inactive,
        }
    }

    pub(crate) fn describe(&self) -> String {
        format!(
            "{:<8} {} -> {}  @ {:.2} u/s",
            self.state,
            fmt_vec3(self.start),
            fmt_vec3(self.end),
            self.speed
        )
    }
}

impl BehaviorDescribe for Scale {
    fn describe(&self) -> String {
        Self::describe(self)
    }
}

#[derive(Component, Clone, Debug, Behavior)]
#[behavior_policy = "state_based"]
pub(crate) struct Tint {
    start: Color,
    pub(crate) current: Color,
    end: Color,
    speed: f32,
    #[behavior_state]
    state: BehaviorState,
}

impl Tint {
    pub(crate) fn new(start: Color, end: Color, speed: f32) -> Self {
        Self {
            start,
            current: start,
            end,
            speed,
            state: BehaviorState::Inactive,
        }
    }

    pub(crate) fn describe(&self) -> String {
        format!(
            "{:<8} {} -> {}  @ {:.2} blend/s",
            self.state,
            fmt_color(self.start),
            fmt_color(self.end),
            self.speed
        )
    }
}

impl BehaviorDescribe for Tint {
    fn describe(&self) -> String {
        Self::describe(self)
    }
}

#[inline]
fn activate_state(state: &mut BehaviorState) -> BehaviorState {
    let previous = *state;
    if previous == BehaviorState::Start {
        *state = BehaviorState::Running;
    }
    previous
}

#[inline]
fn advance_translate(
    delta: f32,
    entity: Entity,
    transform: &mut Transform,
    translate: &mut Translate,
    transitions: &mut Transitions,
    type_id: TypeId,
) {
    let previous = activate_state(&mut translate.state);
    if !translate.state.is_active() {
        return;
    }

    let step = translate.speed * delta;
    let offset = translate.end - transform.translation;
    let distance = offset.length();
    if distance <= step || distance <= EPSILON {
        transform.translation = translate.end;
        translate.state = BehaviorState::Success;
    } else {
        transform.translation += offset.normalize() * step;
    }

    record_transition(transitions, entity, type_id, previous, translate.state);
}

#[inline]
fn advance_rotate(
    delta: f32,
    entity: Entity,
    transform: &mut Transform,
    rotate: &mut Rotate,
    transitions: &mut Transitions,
    type_id: TypeId,
) {
    let previous = activate_state(&mut rotate.state);
    if !rotate.state.is_active() {
        return;
    }

    let step = rotate.speed * delta;
    let angle = transform.rotation.angle_between(rotate.end);
    if angle <= step.to_radians() || angle <= EPSILON {
        transform.rotation = rotate.end;
        rotate.state = BehaviorState::Success;
    } else {
        let t = (step.to_radians() / angle).clamp(0.0, 1.0);
        transform.rotation = transform.rotation.slerp(rotate.end, t);
    }

    record_transition(transitions, entity, type_id, previous, rotate.state);
}

#[inline]
fn advance_scale(
    delta: f32,
    entity: Entity,
    transform: &mut Transform,
    scale: &mut Scale,
    transitions: &mut Transitions,
    type_id: TypeId,
) {
    let previous = activate_state(&mut scale.state);
    if !scale.state.is_active() {
        return;
    }

    let step = scale.speed * delta;
    let offset = scale.end - transform.scale;
    let distance = offset.length();
    if distance <= step || distance <= EPSILON {
        transform.scale = scale.end;
        scale.state = BehaviorState::Success;
    } else {
        transform.scale += offset.normalize() * step;
    }

    record_transition(transitions, entity, type_id, previous, scale.state);
}

#[inline]
fn advance_tint(
    delta: f32,
    entity: Entity,
    tint: &mut Tint,
    transitions: &mut Transitions,
    type_id: TypeId,
) {
    let previous = activate_state(&mut tint.state);
    if !tint.state.is_active() {
        return;
    }

    let current = tint.current.to_srgba();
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

    tint.current = next;

    if error <= EPSILON {
        tint.current = tint.end;
        tint.state = BehaviorState::Success;
    }

    record_transition(transitions, entity, type_id, previous, tint.state);
}

#[allow(dead_code)]
pub(crate) fn translate_system(
    time: Res<Time>,
    mut commands: Commands,
    mut transitions: Local<'_, Transitions>,
    mut query: Query<(Entity, &mut Transform, &mut Translate), With<DemoCube>>,
) {
    let delta = time.delta_secs();
    let type_id = TypeId::of::<Translate>();
    transitions.clear();

    for (entity, mut transform, mut translate) in &mut query {
        advance_translate(
            delta,
            entity,
            &mut transform,
            &mut translate,
            &mut transitions,
            type_id,
        );
    }

    flush_transitions(&mut commands, &mut transitions);
}

#[allow(dead_code)]
pub(crate) fn rotate_system(
    time: Res<Time>,
    mut commands: Commands,
    mut transitions: Local<'_, Transitions>,
    mut query: Query<(Entity, &mut Transform, &mut Rotate), With<DemoCube>>,
) {
    let delta = time.delta_secs();
    let type_id = TypeId::of::<Rotate>();
    transitions.clear();

    for (entity, mut transform, mut rotate) in &mut query {
        advance_rotate(
            delta,
            entity,
            &mut transform,
            &mut rotate,
            &mut transitions,
            type_id,
        );
    }

    flush_transitions(&mut commands, &mut transitions);
}

#[allow(dead_code)]
pub(crate) fn scale_system(
    time: Res<Time>,
    mut commands: Commands,
    mut transitions: Local<'_, Transitions>,
    mut query: Query<(Entity, &mut Transform, &mut Scale), With<DemoCube>>,
) {
    let delta = time.delta_secs();
    let type_id = TypeId::of::<Scale>();
    transitions.clear();

    for (entity, mut transform, mut scale) in &mut query {
        advance_scale(
            delta,
            entity,
            &mut transform,
            &mut scale,
            &mut transitions,
            type_id,
        );
    }

    flush_transitions(&mut commands, &mut transitions);
}

#[allow(dead_code)]
pub(crate) fn tint_system(
    time: Res<Time>,
    mut commands: Commands,
    mut transitions: Local<'_, Transitions>,
    mut query: Query<(Entity, &mut Tint), With<DemoCube>>,
) {
    let delta = time.delta_secs();
    let type_id = TypeId::of::<Tint>();
    transitions.clear();

    for (entity, mut tint) in &mut query {
        advance_tint(delta, entity, &mut tint, &mut transitions, type_id);
    }

    flush_transitions(&mut commands, &mut transitions);
}

#[allow(dead_code)]
pub(crate) fn update_all_behaviors(
    time: Res<Time>,
    mut commands: Commands,
    mut transitions: Local<'_, Transitions>,
    mut query: Query<
        (
            Entity,
            &mut Transform,
            &mut Translate,
            &mut Rotate,
            &mut Scale,
            &mut Tint,
        ),
        With<DemoCube>,
    >,
) {
    let delta = time.delta_secs();
    let translate_type_id = TypeId::of::<Translate>();
    let rotate_type_id = TypeId::of::<Rotate>();
    let scale_type_id = TypeId::of::<Scale>();
    let tint_type_id = TypeId::of::<Tint>();
    transitions.clear();

    for (entity, mut transform, mut translate, mut rotate, mut scale, mut tint) in &mut query {
        advance_translate(
            delta,
            entity,
            &mut transform,
            &mut translate,
            &mut transitions,
            translate_type_id,
        );
        advance_rotate(
            delta,
            entity,
            &mut transform,
            &mut rotate,
            &mut transitions,
            rotate_type_id,
        );
        advance_scale(
            delta,
            entity,
            &mut transform,
            &mut scale,
            &mut transitions,
            scale_type_id,
        );
        advance_tint(delta, entity, &mut tint, &mut transitions, tint_type_id);
    }

    flush_transitions(&mut commands, &mut transitions);
}

#[allow(dead_code)]
pub(crate) fn sync_tint_materials(
    mut materials: ResMut<Assets<StandardMaterial>>,
    query: Query<(&Tint, &MeshMaterial3d<StandardMaterial>), Changed<Tint>>,
) {
    for (tint, material_handle) in &query {
        if let Some(material) = materials.get_mut(&material_handle.0) {
            material.base_color = tint.current;
        }
    }
}
