use bevy::prelude::*;
use bevy_behaviors::prelude::*;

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
                    font_size: 14.0,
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
    plans: Query<'_, '_, Entity, With<BehaviorPlan>>,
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

fn update_behavior_inspector(
    registry: Res<'_, BehaviorRegistry>,
    selection: Res<'_, BehaviorInspectorSelection>,
    plans: Query<'_, '_, (Entity, Option<&Name>, &BehaviorPlan)>,
    mut panel_query: Query<'_, '_, &mut BackgroundColor, With<BehaviorInspectorPanel>>,
    mut text_query: Query<'_, '_, &mut Text, With<BehaviorInspectorText>>,
) {
    let Some((entity, name, plan)) = selected_plan(&selection, &plans) else {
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
        background.0 = inspector_color(plan.state);
    }

    if let Ok(mut text) = text_query.single_mut() {
        text.0 = build_inspector_text(entity, name, plan, &registry);
    }
}

fn selected_plan<'w, 's>(
    selection: &BehaviorInspectorSelection,
    plans: &'w Query<'w, 's, (Entity, Option<&Name>, &BehaviorPlan)>,
) -> Option<(Entity, Option<&'w Name>, &'w BehaviorPlan)> {
    let mut first = None;

    for (entity, name, plan) in plans.iter() {
        if first.is_none() {
            first = Some((entity, name, plan));
        }

        if selection.selected == Some(entity) {
            return Some((entity, name, plan));
        }
    }

    first
}

fn build_inspector_text(
    entity: Entity,
    name: Option<&Name>,
    plan: &BehaviorPlan,
    registry: &BehaviorRegistry,
) -> String {
    let mut lines = Vec::with_capacity(32);

    lines.push("Behavior inspector".to_string());
    lines.push(format!(
        "Target: {} ({entity:?})",
        name.map_or_else(|| "<unnamed>".to_string(), |name| name.as_str().to_string())
    ));
    lines.push(format!(
        "Plan: {}  Phase: {}  Active: {}  Remaining: {}",
        plan.state,
        phase_label(plan),
        plan.active_phase.is_some(),
        remaining_entries(plan)
    ));
    lines.push(String::new());
    lines.push("Current phase".to_string());

    if let Some(active) = &plan.active_phase {
        for (index, entry) in active.entries.iter().enumerate() {
            let meta = registry.meta(entry.id).copied();
            let kind_name = meta.map_or("<behavior>", |meta| meta.kind_name);
            let lanes = registry.lanes_to_string(entry.lanes);
            lines.push(format!(
                "  [{index}] {:<18} lanes {:<28} {}",
                kind_name,
                if lanes.is_empty() { "(none)" } else { &lanes },
                entry.status
            ));
        }
    } else if let Some(phase) = plan.plan.phases.get(plan.phase_index) {
        for (index, entry) in phase.entries.iter().enumerate() {
            let meta = registry.meta(entry.id).copied();
            let kind_name = meta.map_or("<behavior>", |meta| meta.kind_name);
            let lanes = registry.lanes_to_string(entry.lanes);
            lines.push(format!(
                "  [{index}] {:<18} lanes {:<28} {}",
                kind_name,
                if lanes.is_empty() { "(none)" } else { &lanes },
                entry.status()
            ));
        }
    } else {
        lines.push("  (no current phase)".to_string());
    }

    lines.push(String::new());
    lines.push("Controls: ArrowLeft / ArrowRight".to_string());
    lines.join("\n")
}

fn phase_label(plan: &BehaviorPlan) -> String {
    let total_phases = plan.plan.phases.len();

    if total_phases == 0 {
        "0/0".to_string()
    } else if plan.phase_index >= total_phases {
        format!("{total_phases}/{total_phases} (done)")
    } else {
        format!("{}/{}", plan.phase_index + 1, total_phases)
    }
}

fn remaining_entries(plan: &BehaviorPlan) -> u32 {
    plan.active_phase
        .as_ref()
        .map_or(0, |phase| phase.remaining)
}

fn inspector_color(state: BehaviorPlanState) -> Color {
    match state {
        BehaviorPlanState::Idle => Color::srgba(0.04, 0.05, 0.07, 0.82),
        BehaviorPlanState::Activating => Color::srgba(0.18, 0.20, 0.24, 0.84),
        BehaviorPlanState::Running => Color::srgba(0.09, 0.08, 0.02, 0.84),
        BehaviorPlanState::Success => Color::srgba(0.04, 0.16, 0.08, 0.84),
        BehaviorPlanState::Cancelled => Color::srgba(0.20, 0.09, 0.08, 0.84),
        BehaviorPlanState::Error => Color::srgba(0.24, 0.06, 0.06, 0.84),
    }
}
