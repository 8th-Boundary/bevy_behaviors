use bevy::prelude::*;
use bevy_behaviors::prelude::*;

use crate::app::behaviors::{Rotate, Scale, Tint, Translate};

#[derive(Component)]
struct BehaviorInspectorPanel;

#[derive(Component)]
struct BehaviorInspectorText;

#[derive(Resource, Debug, Default)]
pub struct BehaviorInspectorSelection {
    selected: Option<Entity>,
}

pub struct BehaviorInspectorPlugin;

impl Plugin for BehaviorInspectorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BehaviorInspectorSelection>()
            .add_systems(Startup, setup_behavior_inspector_ui)
            .add_systems(
                PostUpdate,
                (
                    update_behavior_inspector_selection,
                    update_behavior_inspector,
                )
                    .chain(),
            );
    }
}

fn setup_behavior_inspector_ui(mut commands: Commands) {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(12.0),
                top: Val::Px(12.0),
                width: Val::Px(600.0),
                padding: UiRect::all(Val::Px(12.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.02, 0.03, 0.82)),
            BehaviorInspectorPanel,
        ))
        .with_children(|parent| {
            parent.spawn((
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(14.0),
                    ..default()
                },
                TextColor(Color::WHITE),
                BehaviorInspectorText,
            ));
        });
}

fn update_behavior_inspector_selection(
    input: Res<'_, ButtonInput<KeyCode>>,
    mut selection: ResMut<'_, BehaviorInspectorSelection>,
    plans: Query<'_, '_, Entity, With<Plan>>,
) {
    let targets: Vec<Entity> = plans.iter().collect();
    if targets.is_empty() {
        selection.selected = None;
        return;
    }

    let current_index = selection
        .selected
        .and_then(|entity| targets.iter().position(|candidate| *candidate == entity))
        .unwrap_or(0);

    let mut next_index = current_index;
    if input.just_pressed(KeyCode::ArrowRight) || input.just_pressed(KeyCode::PageDown) {
        next_index = (current_index + 1) % targets.len();
    } else if input.just_pressed(KeyCode::ArrowLeft) || input.just_pressed(KeyCode::PageUp) {
        next_index = if current_index == 0 {
            targets.len() - 1
        } else {
            current_index - 1
        };
    }

    selection.selected = Some(targets[next_index]);
}

#[allow(clippy::type_complexity)]
fn update_behavior_inspector(
    selection: Res<'_, BehaviorInspectorSelection>,
    plans: Query<
        '_,
        '_,
        (
            Entity,
            Option<&Name>,
            &Plan,
            Option<&Translate>,
            Option<&Rotate>,
            Option<&Scale>,
            Option<&Tint>,
        ),
    >,
    mut panel_query: Query<'_, '_, &mut BackgroundColor, With<BehaviorInspectorPanel>>,
    mut text_query: Query<'_, '_, &mut Text, With<BehaviorInspectorText>>,
) {
    let Some((entity, name, plan, translate, rotate, scale, tint)) =
        selected_plan(&selection, &plans)
    else {
        if let Ok(mut background) = panel_query.single_mut() {
            background.0 = Color::srgba(0.04, 0.05, 0.07, 0.82);
        }

        if let Ok(mut text) = text_query.single_mut() {
            text.0 = [
                "Behavior inspector".to_string(),
                String::new(),
                "No behavior plans are available.".to_string(),
                "Select an entity with ArrowLeft / ArrowRight.".to_string(),
            ]
            .join("\n");
        }
        return;
    };

    if let Ok(mut background) = panel_query.single_mut() {
        background.0 = inspector_color(plan.state());
    }

    if let Ok(mut text) = text_query.single_mut() {
        text.0 = build_inspector_text(entity, name, plan, translate, rotate, scale, tint);
    }
}

#[allow(clippy::type_complexity)]
fn selected_plan<'w, 's>(
    selection: &BehaviorInspectorSelection,
    plans: &'w Query<
        'w,
        's,
        (
            Entity,
            Option<&Name>,
            &Plan,
            Option<&Translate>,
            Option<&Rotate>,
            Option<&Scale>,
            Option<&Tint>,
        ),
    >,
) -> Option<(
    Entity,
    Option<&'w Name>,
    &'w Plan,
    Option<&'w Translate>,
    Option<&'w Rotate>,
    Option<&'w Scale>,
    Option<&'w Tint>,
)> {
    let mut first = None;

    for (entity, name, plan, translate, rotate, scale, tint) in plans.iter() {
        if first.is_none() {
            first = Some((entity, name, plan, translate, rotate, scale, tint));
        }

        if selection.selected == Some(entity) {
            return Some((entity, name, plan, translate, rotate, scale, tint));
        }
    }

    first
}

fn build_inspector_text(
    entity: Entity,
    name: Option<&Name>,
    plan: &Plan,
    translate: Option<&Translate>,
    rotate: Option<&Rotate>,
    scale: Option<&Scale>,
    tint: Option<&Tint>,
) -> String {
    let mut lines = Vec::with_capacity(32);

    lines.push("Behavior inspector".to_string());
    lines.push(format!(
        "Target: {} ({entity:?})",
        name.map_or_else(|| "<unnamed>".to_string(), |name| name.as_str().to_string())
    ));
    lines.push(format!(
        "Plan: {}  Phase: {}  Active: {}  Remaining: {}",
        plan.state(),
        phase_label(plan),
        plan.current().status.is_active(),
        remaining_entries(plan)
    ));
    lines.push(format!(
        "Progress: total={} running={} success={} cancelled={} error={}",
        plan.progress().total,
        plan.progress().running,
        plan.progress().success,
        plan.progress().cancelled,
        plan.progress().error
    ));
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
    lines.push("Controls: ArrowLeft / ArrowRight".to_string());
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

fn remaining_entries(plan: &Plan) -> u32 {
    plan.progress().running as u32
}

fn inspector_color(state: PlanState) -> Color {
    match state {
        PlanState::Inactive => Color::srgba(0.04, 0.05, 0.07, 0.82),
        PlanState::Running => Color::srgba(0.09, 0.08, 0.02, 0.84),
        PlanState::Success => Color::srgba(0.04, 0.16, 0.08, 0.84),
        PlanState::Failure => Color::srgba(0.24, 0.13, 0.03, 0.84),
        PlanState::Cancelled => Color::srgba(0.20, 0.09, 0.08, 0.84),
        PlanState::Error => Color::srgba(0.24, 0.06, 0.06, 0.84),
    }
}
