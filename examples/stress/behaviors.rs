use bevy::prelude::*;
use bevy_behaviors::prelude::*;
use bevy_behaviors_derive::Behavior;
use bevy_semantics::{semantic_kinds, SemanticComponent, SemanticComponents, Semantics};
use smallvec::SmallVec;
use std::any::TypeId;

use super::scene::{BenchColor, BenchEntity, BenchPosition, BenchRotation, BenchScale};

const EPSILON: f32 = 0.0001;
type Transitions = SmallVec<[BehaviorTransition; 16]>;

semantic_kinds! {
    pub(crate) const STRESS_BEHAVIOR_KINDS = {
        TRANSLATE_KIND = "Translate",
        ROTATE_KIND = "Rotate",
        SCALE_KIND = "Scale",
        TINT_KIND = "Tint",
    };
}

pub(crate) fn verify_semantic_identities() {
    assert_eq!(Translate::KIND, TRANSLATE_KIND);
    assert_eq!(Rotate::KIND, ROTATE_KIND);
    assert_eq!(Scale::KIND, SCALE_KIND);
    assert_eq!(Tint::KIND, TINT_KIND);
}

pub(crate) fn register_stress_semantics(app: &mut App) {
    app.world_mut()
        .resource_mut::<Semantics>()
        .register_consts(STRESS_BEHAVIOR_KINDS)
        .expect("stress behavior kind declarations must be valid");
    app.register_semantic_behavior::<Translate>()
        .register_semantic_behavior::<Rotate>()
        .register_semantic_behavior::<Scale>()
        .register_semantic_behavior::<Tint>();

    debug_assert_eq!(
        app.world().resource::<SemanticComponents>().len(),
        STRESS_BEHAVIOR_KINDS.len()
    );
}

fn flush_transitions(commands: &mut Commands<'_, '_>, transitions: &mut Transitions) {
    if !transitions.is_empty() {
        commands.queue(BehaviorTransitionBatch::from_iter(transitions.drain(..)));
    }
}

fn record_transition(
    transitions: &mut Transitions,
    entity: Entity,
    type_id: TypeId,
    from: BehaviorState,
    to: BehaviorState,
) {
    if from != to && to.is_terminal() {
        transitions.push(BehaviorTransition::new(entity, type_id, from, to));
    }
}

#[derive(Component, Clone, Debug, Behavior)]
#[behavior_policy = "state_based"]
#[semantic(kind = "Translate")]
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
#[semantic(kind = "Rotate")]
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
#[semantic(kind = "Scale")]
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
#[semantic(kind = "Tint")]
pub(crate) struct Tint {
    start: [f32; 4],
    current: [f32; 4],
    end: [f32; 4],
    speed: f32,
    #[behavior_state]
    state: BehaviorState,
}

impl Tint {
    pub(crate) fn new(start: Color, end: Color, speed: f32) -> Self {
        Self {
            start: color_to_linear_array(start),
            current: color_to_linear_array(start),
            end: color_to_linear_array(end),
            speed,
            state: BehaviorState::Inactive,
        }
    }

    #[inline]
    pub(crate) fn current_color(&self) -> Color {
        linear_array_to_color(self.current)
    }
}

#[inline]
fn color_to_linear_array(color: Color) -> [f32; 4] {
    let linear = color.to_linear();
    [linear.red, linear.green, linear.blue, linear.alpha]
}

#[inline]
fn linear_array_to_color(color: [f32; 4]) -> Color {
    Color::linear_rgba(color[0], color[1], color[2], color[3])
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

        let step = tint.speed.clamp(0.0, 1.0);
        let next = [
            tint.current[0] + (tint.end[0] - tint.current[0]) * step,
            tint.current[1] + (tint.end[1] - tint.current[1]) * step,
            tint.current[2] + (tint.end[2] - tint.current[2]) * step,
            tint.current[3] + (tint.end[3] - tint.current[3]) * step,
        ];

        let error = (next[0] - tint.end[0]).abs()
            + (next[1] - tint.end[1]).abs()
            + (next[2] - tint.end[2]).abs()
            + (next[3] - tint.end[3]).abs();

        tint.current = next;
        color.0 = tint.current_color();

        if error <= EPSILON {
            tint.current = tint.end;
            color.0 = tint.current_color();
            tint.state = BehaviorState::Success;
        }

        record_transition(&mut transitions, entity, type_id, previous, tint.state);
    }

    flush_transitions(&mut commands, &mut transitions);
}
