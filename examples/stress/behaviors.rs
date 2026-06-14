use bevy::prelude::*;
use bevy_behaviors::prelude::*;
use bevy_behaviors_derive::Behavior;
use smallvec::SmallVec;
use std::any::TypeId;

use super::scene::{BenchColor, BenchEntity, BenchPosition, BenchRotation, BenchScale};

const EPSILON: f32 = 0.0001;
type Transitions = SmallVec<[BehaviorTransition; 16]>;

fn flush_transitions(commands: &mut Commands<'_, '_>, transitions: &mut Transitions) {
    if !transitions.is_empty() {
        commands.queue(BehaviorTransitionBatch::from_iter(std::mem::take(
            transitions,
        )));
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
}

pub(crate) fn translate_system(
    mut commands: Commands,
    mut transitions: Local<'_, Transitions>,
    mut query: Query<(Entity, &mut BenchPosition, &mut Translate), With<BenchEntity>>,
) {
    let type_id = TypeId::of::<Translate>();
    transitions.clear();

    for (entity, mut position, mut translate) in &mut query {
        let previous = translate.state;
        if previous == BehaviorState::Start {
            translate.state = BehaviorState::Running;
        }

        if !translate.state.is_active() {
            continue;
        }

        let step = translate.speed.max(0.0);
        let offset = translate.end - position.0;
        let distance = offset.length();
        if distance <= step || distance <= EPSILON {
            position.0 = translate.end;
            translate.state = BehaviorState::Success;
        } else {
            position.0 += offset.normalize() * step;
        }

        record_transition(&mut transitions, entity, type_id, previous, translate.state);
    }

    flush_transitions(&mut commands, &mut transitions);
}

pub(crate) fn rotate_system(
    mut commands: Commands,
    mut transitions: Local<'_, Transitions>,
    mut query: Query<(Entity, &mut BenchRotation, &mut Rotate), With<BenchEntity>>,
) {
    let type_id = TypeId::of::<Rotate>();
    transitions.clear();

    for (entity, mut rotation, mut rotate) in &mut query {
        let previous = rotate.state;
        if previous == BehaviorState::Start {
            rotate.state = BehaviorState::Running;
        }

        if !rotate.state.is_active() {
            continue;
        }

        let step = rotate.speed.max(0.0).to_radians();
        let angle = rotation.0.angle_between(rotate.end);
        if angle <= step || angle <= EPSILON {
            rotation.0 = rotate.end;
            rotate.state = BehaviorState::Success;
        } else {
            let t = (step / angle).clamp(0.0, 1.0);
            rotation.0 = rotation.0.slerp(rotate.end, t);
        }

        record_transition(&mut transitions, entity, type_id, previous, rotate.state);
    }

    flush_transitions(&mut commands, &mut transitions);
}

pub(crate) fn scale_system(
    mut commands: Commands,
    mut transitions: Local<'_, Transitions>,
    mut query: Query<(Entity, &mut BenchScale, &mut Scale), With<BenchEntity>>,
) {
    let type_id = TypeId::of::<Scale>();
    transitions.clear();

    for (entity, mut scale_value, mut scale) in &mut query {
        let previous = scale.state;
        if previous == BehaviorState::Start {
            scale.state = BehaviorState::Running;
        }

        if !scale.state.is_active() {
            continue;
        }

        let step = scale.speed.max(0.0);
        let offset = scale.end - scale_value.0;
        let distance = offset.length();
        if distance <= step || distance <= EPSILON {
            scale_value.0 = scale.end;
            scale.state = BehaviorState::Success;
        } else {
            scale_value.0 += offset.normalize() * step;
        }

        record_transition(&mut transitions, entity, type_id, previous, scale.state);
    }

    flush_transitions(&mut commands, &mut transitions);
}

pub(crate) fn tint_system(
    mut commands: Commands,
    mut transitions: Local<'_, Transitions>,
    mut query: Query<(Entity, &mut BenchColor, &mut Tint), With<BenchEntity>>,
) {
    let type_id = TypeId::of::<Tint>();
    transitions.clear();

    for (entity, mut color, mut tint) in &mut query {
        let previous = tint.state;
        if previous == BehaviorState::Start {
            tint.state = BehaviorState::Running;
        }

        if !tint.state.is_active() {
            continue;
        }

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
        tint.current = next;

        if error <= EPSILON {
            color.0 = tint.end;
            tint.current = tint.end;
            tint.state = BehaviorState::Success;
        }

        record_transition(&mut transitions, entity, type_id, previous, tint.state);
    }

    flush_transitions(&mut commands, &mut transitions);
}
