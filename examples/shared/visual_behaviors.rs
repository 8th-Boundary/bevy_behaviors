use bevy::prelude::*;
use bevy_behaviors::prelude::*;
use bevy_behaviors_derive::Behavior;
use bevy_semantics::{kind, Kind, SemanticComponent};

use super::util::{fmt_color, fmt_vec3, fmt_yaw_deg};

#[path = "visual_behaviors/systems.rs"]
mod systems;

#[allow(unused_imports)]
pub(crate) use systems::{
    refresh_active_behaviors, rotate_system, scale_system, sync_tint_materials, tint_system,
    translate_system, update_active_behaviors, update_all_behaviors,
};

pub(crate) const TRANSLATE_KIND: Kind = kind!("Translate");
pub(crate) const ROTATE_KIND: Kind = kind!("Rotate");
pub(crate) const SCALE_KIND: Kind = kind!("Scale");
pub(crate) const TINT_KIND: Kind = kind!("Tint");

pub(crate) fn verify_semantic_identities() {
    assert_eq!(Translate::KIND, TRANSLATE_KIND);
    assert_eq!(Rotate::KIND, ROTATE_KIND);
    assert_eq!(Scale::KIND, SCALE_KIND);
    assert_eq!(Tint::KIND, TINT_KIND);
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
