use bevy::{ecs::batching::BatchingStrategy, prelude::*};
use bevy_behaviors::prelude::*;
use bevy_behaviors_derive::Behavior;
use smallvec::SmallVec;
use std::{
    any::TypeId,
    sync::{Arc, Mutex},
};

use super::scene::DemoCube;
use super::util::{fmt_color, fmt_vec3, fmt_yaw_deg};

const EPSILON: f32 = 0.01;
const ACTIVE_TRANSLATE: u8 = 1 << 0;
const ACTIVE_ROTATE: u8 = 1 << 1;
const ACTIVE_SCALE: u8 = 1 << 2;
const ACTIVE_TINT: u8 = 1 << 3;

type Transitions = SmallVec<[BehaviorTransition; 16]>;

#[derive(Clone, Default)]
struct TransitionBatches(Arc<Mutex<Vec<Transitions>>>);

struct TransitionCollector {
    batches: TransitionBatches,
    transitions: Transitions,
}

impl TransitionCollector {
    fn new(batches: TransitionBatches) -> Self {
        Self {
            batches,
            transitions: Transitions::new(),
        }
    }
}

impl Drop for TransitionCollector {
    fn drop(&mut self) {
        if self.transitions.is_empty() {
            return;
        }

        let mut batches = self
            .batches
            .0
            .lock()
            .expect("transition batches lock poisoned");
        batches.push(std::mem::take(&mut self.transitions));
    }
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

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ActiveBehaviors(u8);

impl ActiveBehaviors {
    #[inline]
    fn from_states(
        translate: BehaviorState,
        rotate: BehaviorState,
        scale: BehaviorState,
        tint: BehaviorState,
    ) -> Self {
        let mut bits = 0;
        if translate.is_active() {
            bits |= ACTIVE_TRANSLATE;
        }
        if rotate.is_active() {
            bits |= ACTIVE_ROTATE;
        }
        if scale.is_active() {
            bits |= ACTIVE_SCALE;
        }
        if tint.is_active() {
            bits |= ACTIVE_TINT;
        }
        Self(bits)
    }

    #[inline]
    fn contains(self, bit: u8) -> bool {
        self.0 & bit != 0
    }

    #[inline]
    fn remove(&mut self, bit: u8) {
        self.0 &= !bit;
    }

    #[inline]
    fn is_empty(self) -> bool {
        self.0 == 0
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

    #[allow(dead_code)]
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

    #[allow(dead_code)]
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

    #[allow(dead_code)]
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

#[derive(Component, Clone, Debug, Behavior)]
#[behavior_policy = "state_based"]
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
    #[allow(dead_code)]
    pub(crate) fn current_linear(&self) -> [f32; 4] {
        self.current
    }

    #[inline]
    pub(crate) fn current_color(&self) -> Color {
        linear_array_to_color(self.current)
    }

    #[allow(dead_code)]
    pub(crate) fn describe(&self) -> String {
        format!(
            "{:<8} {} -> {}  @ {:.2} blend/s",
            self.state,
            fmt_color(linear_array_to_color(self.start)),
            fmt_color(linear_array_to_color(self.end)),
            self.speed
        )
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

    let step = (tint.speed * delta).clamp(0.0, 1.0);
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
#[allow(clippy::type_complexity)]
pub(crate) fn refresh_active_behaviors(
    mut commands: Commands,
    mut query: Query<
        (
            Entity,
            &Translate,
            &Rotate,
            &Scale,
            &Tint,
            Option<&ActiveBehaviors>,
        ),
        (
            With<DemoCube>,
            Or<(
                Changed<Translate>,
                Changed<Rotate>,
                Changed<Scale>,
                Changed<Tint>,
            )>,
        ),
    >,
) {
    for (entity, translate, rotate, scale, tint, active) in &mut query {
        let next =
            ActiveBehaviors::from_states(translate.state, rotate.state, scale.state, tint.state);

        match (active, next.is_empty()) {
            (Some(_), true) => {
                commands.entity(entity).remove::<ActiveBehaviors>();
            }
            (Some(current), false) if *current != next => {
                commands.entity(entity).insert(next);
            }
            (None, false) => {
                commands.entity(entity).insert(next);
            }
            _ => {}
        }
    }
}

#[allow(dead_code)]
#[allow(clippy::type_complexity)]
pub(crate) fn update_active_behaviors(
    time: Res<Time>,
    mut commands: Commands,
    mut query: Query<
        (
            Entity,
            &mut ActiveBehaviors,
            &mut Transform,
            &mut Translate,
            &mut Rotate,
            &mut Scale,
            &mut Tint,
        ),
        (With<DemoCube>, With<ActiveBehaviors>),
    >,
) {
    let delta = time.delta_secs();
    let translate_type_id = TypeId::of::<Translate>();
    let rotate_type_id = TypeId::of::<Rotate>();
    let scale_type_id = TypeId::of::<Scale>();
    let tint_type_id = TypeId::of::<Tint>();
    let batches = TransitionBatches::default();

    query
        .par_iter_mut()
        .batching_strategy(
            BatchingStrategy::new()
                .min_batch_size(512)
                .max_batch_size(4096),
        )
        .for_each_init(
            || TransitionCollector::new(batches.clone()),
            |collector,
             (
                entity,
                mut active,
                mut transform,
                mut translate,
                mut rotate,
                mut scale,
                mut tint,
            )| {
                if active.is_empty() {
                    return;
                }

                if active.contains(ACTIVE_TRANSLATE) {
                    advance_translate(
                        delta,
                        entity,
                        &mut transform,
                        &mut translate,
                        &mut collector.transitions,
                        translate_type_id,
                    );
                    if !translate.state.is_active() {
                        active.remove(ACTIVE_TRANSLATE);
                    }
                }

                if active.contains(ACTIVE_ROTATE) {
                    advance_rotate(
                        delta,
                        entity,
                        &mut transform,
                        &mut rotate,
                        &mut collector.transitions,
                        rotate_type_id,
                    );
                    if !rotate.state.is_active() {
                        active.remove(ACTIVE_ROTATE);
                    }
                }

                if active.contains(ACTIVE_SCALE) {
                    advance_scale(
                        delta,
                        entity,
                        &mut transform,
                        &mut scale,
                        &mut collector.transitions,
                        scale_type_id,
                    );
                    if !scale.state.is_active() {
                        active.remove(ACTIVE_SCALE);
                    }
                }

                if active.contains(ACTIVE_TINT) {
                    advance_tint(
                        delta,
                        entity,
                        &mut tint,
                        &mut collector.transitions,
                        tint_type_id,
                    );
                    if !tint.state.is_active() {
                        active.remove(ACTIVE_TINT);
                    }
                }
            },
        );

    let mut batches = batches.0.lock().expect("transition batches lock poisoned");
    for mut batch in batches.drain(..) {
        flush_transitions(&mut commands, &mut batch);
    }
}

#[allow(dead_code)]
#[allow(clippy::type_complexity)]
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
        if let Some(mut material) = materials.get_mut(&material_handle.0) {
            material.base_color = tint.current_color();
        }
    }
}
