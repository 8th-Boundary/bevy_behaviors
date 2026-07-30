use std::collections::VecDeque;
use std::fmt;

use bevy::prelude::*;
use bevy_behaviors::prelude::*;
use bevy_semantics::SemanticComponents;

use super::behaviors::{Rotate, Scale, Tint, Translate};
use super::scene::{DemoCube, PrimaryDemoCube};
use super::util::{fmt_color, fmt_vec3, fmt_yaw_deg};

#[derive(Component)]
pub(crate) struct HudPanel;

#[derive(Component)]
pub(crate) struct HudText;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PlanSnapshot {
    phase_index: usize,
    state: PlanState,
    phase_status: PhaseStatus,
    active: bool,
}

impl PlanSnapshot {
    fn from_plan(plan: &Plan) -> Self {
        Self {
            phase_index: plan.current().index as usize,
            state: plan.state(),
            phase_status: plan.current().status,
            active: plan.current().status.is_active(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum PlanEvent {
    PlanStarted,
    PhaseStarted(usize),
    PhaseEnded(usize),
    PlanEnded(PlanState),
}

impl fmt::Display for PlanEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PlanEvent::PlanStarted => f.write_str("Plan started"),
            PlanEvent::PhaseStarted(index) => write!(f, "Phase {index} started"),
            PlanEvent::PhaseEnded(index) => write!(f, "Phase {index} ended"),
            PlanEvent::PlanEnded(state) => write!(f, "Plan ended ({state})"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct TimedPlanEvent {
    time_secs: f64,
    event: PlanEvent,
}

impl fmt::Display for TimedPlanEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:>6.2}s  {}", self.time_secs, self.event)
    }
}

#[derive(Resource, Debug, Default)]
pub(crate) struct PlanTracker {
    last_snapshot: Option<PlanSnapshot>,
    events: VecDeque<TimedPlanEvent>,
}

impl PlanTracker {
    fn observe(&mut self, time_secs: f64, current: PlanSnapshot) {
        match self.last_snapshot {
            None => {
                if !current.state.is_inactive() {
                    self.push_event(time_secs, PlanEvent::PlanStarted);
                    if current.active {
                        self.push_event(
                            time_secs,
                            PlanEvent::PhaseStarted(current.phase_index + 1),
                        );
                    }
                    if current.state.is_terminal() {
                        self.push_event(time_secs, PlanEvent::PlanEnded(current.state));
                    }
                }
            }
            Some(previous) => {
                if previous.state.is_inactive() && !current.state.is_inactive() {
                    self.push_event(time_secs, PlanEvent::PlanStarted);
                }

                let phase_changed = previous.phase_index != current.phase_index;

                if previous.active && (!current.active || phase_changed) {
                    self.push_event(time_secs, PlanEvent::PhaseEnded(previous.phase_index + 1));
                }

                if current.active && (!previous.active || phase_changed) {
                    self.push_event(time_secs, PlanEvent::PhaseStarted(current.phase_index + 1));
                }

                if !previous.state.is_terminal() && current.state.is_terminal() {
                    self.push_event(time_secs, PlanEvent::PlanEnded(current.state));
                }
            }
        }

        self.last_snapshot = Some(current);
    }

    fn push_event(&mut self, time_secs: f64, event: PlanEvent) {
        self.events.push_back(TimedPlanEvent { time_secs, event });
        while self.events.len() > 8 {
            self.events.pop_front();
        }
    }
}

pub(crate) fn setup_hud(mut commands: Commands) {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(12.0),
                top: Val::Px(12.0),
                width: Val::Px(560.0),
                padding: UiRect::all(Val::Px(12.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.02, 0.03, 0.80)),
            HudPanel,
        ))
        .with_children(|parent| {
            parent.spawn((
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(15.0),
                    ..default()
                },
                TextColor(Color::WHITE),
                HudText,
            ));
        });
}

pub(crate) fn track_plan_events(
    time: Res<Time>,
    plan_query: Query<&Plan, With<PrimaryDemoCube>>,
    mut tracker: ResMut<PlanTracker>,
) {
    let Ok(plan) = plan_query.single() else {
        return;
    };

    tracker.observe(time.elapsed_secs_f64(), PlanSnapshot::from_plan(plan));
}

#[allow(clippy::type_complexity)]
pub(crate) fn update_hud(
    plan_query: Query<&Plan, With<PrimaryDemoCube>>,
    cube_query: Query<
        (
            &Transform,
            &MeshMaterial3d<StandardMaterial>,
            Option<&Translate>,
            Option<&Rotate>,
            Option<&Scale>,
            Option<&Tint>,
        ),
        With<PrimaryDemoCube>,
    >,
    cube_count_query: Query<Entity, With<DemoCube>>,
    (materials, semantic_components): (Res<Assets<StandardMaterial>>, Res<SemanticComponents>),
    tracker: Res<PlanTracker>,
    mut panel_query: Query<&mut BackgroundColor, With<HudPanel>>,
    mut text_query: Query<&mut Text, With<HudText>>,
) {
    let Ok(plan) = plan_query.single() else {
        return;
    };
    let Ok((transform, material_handle, translate, rotate, scale, tint)) = cube_query.single()
    else {
        return;
    };

    let cube_count = cube_count_query.iter().count();

    if let Ok(mut background) = panel_query.single_mut() {
        background.0 = hud_panel_color(plan.state());
    }

    let material_color = materials
        .get(&material_handle.0)
        .map(|material| material.base_color)
        .unwrap_or(Color::WHITE);

    if let Ok(mut text) = text_query.single_mut() {
        text.0 = build_hud_text(
            plan,
            cube_count,
            transform,
            material_color,
            translate,
            rotate,
            scale,
            tint,
            semantic_components.len(),
            &tracker,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn build_hud_text(
    plan: &Plan,
    cube_count: usize,
    transform: &Transform,
    material_color: Color,
    translate: Option<&Translate>,
    rotate: Option<&Rotate>,
    scale: Option<&Scale>,
    tint: Option<&Tint>,
    semantic_component_count: usize,
    tracker: &PlanTracker,
) -> String {
    let mut lines = Vec::with_capacity(24);

    lines.push("Behaviors demo".to_string());
    lines.push(format!(
        "Plan: {}   Phase: {}   Active entries: {}   Remaining: {}",
        plan.state(),
        phase_label(plan),
        active_entries(translate, rotate, scale, tint),
        remaining_entries(plan)
    ));
    lines.push(format!(
        "Phase progress: total={} running={} success={} cancelled={} error={}",
        plan.progress().total,
        plan.progress().running,
        plan.progress().success,
        plan.progress().cancelled,
        plan.progress().error
    ));
    lines.push(format!("Instances: {}", cube_count));
    lines.push(format!(
        "Semantic behavior kinds registered: {semantic_component_count}"
    ));
    lines.push(String::new());
    lines.push("Primary cube".to_string());
    lines.push(format!("  Position: {}", fmt_vec3(transform.translation)));
    lines.push(format!("  Rotation: {}", fmt_yaw_deg(transform.rotation)));
    lines.push(format!("  Scale: {}", fmt_vec3(transform.scale)));
    lines.push(format!("  Material: {}", fmt_color(material_color)));
    lines.push(String::new());
    lines.push("Behaviors".to_string());
    lines.push(format!(
        "  Translate: {}",
        translate.map_or_else(|| "inactive".to_string(), Translate::describe)
    ));
    lines.push(format!(
        "  Rotate: {}",
        rotate.map_or_else(|| "inactive".to_string(), Rotate::describe)
    ));
    lines.push(format!(
        "  Scale: {}",
        scale.map_or_else(|| "inactive".to_string(), Scale::describe)
    ));
    lines.push(format!(
        "  Color: {}",
        tint.map_or_else(|| "inactive".to_string(), Tint::describe)
    ));
    lines.push(String::new());
    lines.push("Plan events".to_string());

    if tracker.events.is_empty() {
        lines.push("  (waiting for the plan to start)".to_string());
    } else {
        lines.extend(tracker.events.iter().map(|event| format!("  {event}")));
    }

    lines.push(String::new());
    lines.push("Each cube follows a different script:".to_string());
    lines.push("  Primary: translate -> rotate -> scale -> tint".to_string());
    lines.push("  Secondary A: translate -> rotate -> translate + scale -> tint".to_string());
    lines.push("  Secondary B: scale -> tint -> translate + rotate -> translate + rotate + scale -> finish".to_string());

    lines.join("\n")
}

fn phase_label(plan: &Plan) -> String {
    let total_phases = plan.phase_count();

    if plan.state().is_inactive() {
        "idle".to_string()
    } else if total_phases == 0 {
        "0/0".to_string()
    } else if plan.current().index as usize >= total_phases {
        format!("{total_phases}/{total_phases} (done)")
    } else {
        format!("{}/{}", plan.current().index + 1, total_phases)
    }
}

fn active_entries(
    translate: Option<&Translate>,
    rotate: Option<&Rotate>,
    scale: Option<&Scale>,
    tint: Option<&Tint>,
) -> usize {
    [
        translate.is_some_and(|behavior| behavior.state().is_active()),
        rotate.is_some_and(|behavior| behavior.state().is_active()),
        scale.is_some_and(|behavior| behavior.state().is_active()),
        tint.is_some_and(|behavior| behavior.state().is_active()),
    ]
    .into_iter()
    .filter(|is_active| *is_active)
    .count()
}

fn remaining_entries(plan: &Plan) -> u32 {
    plan.progress().running as u32
}

fn hud_panel_color(state: PlanState) -> Color {
    match state {
        PlanState::Inactive => Color::srgba(0.04, 0.05, 0.07, 0.80),
        PlanState::Running => Color::srgba(0.10, 0.08, 0.02, 0.82),
        PlanState::Success => Color::srgba(0.04, 0.16, 0.08, 0.82),
        PlanState::Failure => Color::srgba(0.24, 0.13, 0.03, 0.82),
        PlanState::Cancelled => Color::srgba(0.20, 0.09, 0.08, 0.82),
        PlanState::Error => Color::srgba(0.24, 0.06, 0.06, 0.82),
    }
}
