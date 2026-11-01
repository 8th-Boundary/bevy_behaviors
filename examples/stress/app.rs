use bevy::{
    asset::embedded_asset,
    camera_controller::free_camera::FreeCameraPlugin,
    dev_tools::fps_overlay::FpsOverlayPlugin,
    mesh::MeshTag,
    pbr::MaterialPlugin,
    picking::hover::Hovered,
    prelude::*,
    render::{
        render_asset::RenderAssets,
        renderer::RenderQueue,
        storage::{GpuShaderBuffer, ShaderBuffer},
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
    },
    ui::Pressed,
    ui_widgets::Button,
};
use bevy_behaviors::prelude::*;
use bevy_ecs::schedule::{ApplyDeferred, IntoScheduleConfigs};

#[path = "../shared/visual_behaviors.rs"]
mod behaviors;
#[allow(dead_code)]
mod config;
mod scene;
#[allow(dead_code)]
mod stats;
mod util;

struct StressShaderPlugin;

impl Plugin for StressShaderPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "examples/stress", "shaders/instance_color.wgsl");
    }
}

struct InstanceColorSyncPlugin;

const INSTANCE_COLOR_CHUNK_LEN: usize = 1024;

impl Plugin for InstanceColorSyncPlugin {
    fn build(&self, app: &mut App) {
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };

        render_app
            .init_resource::<ExtractedInstanceColors>()
            .add_systems(ExtractSchedule, extract_instance_colors)
            .add_systems(
                Render,
                sync_instance_colors.in_set(RenderSystems::PrepareResources),
            );
    }
}

#[derive(Resource, Default)]
struct ExtractedInstanceColors {
    handle: Option<Handle<ShaderBuffer>>,
    colors: Vec<[f32; 4]>,
    dirty_chunks: Vec<usize>,
}

struct VisualEntityControlsPlugin;

impl Plugin for VisualEntityControlsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup_visual_entity_controls)
            .add_systems(PostStartup, scene::seed_visual_population)
            .add_systems(Update, update_visual_entity_controls)
            .add_systems(
                PostUpdate,
                refresh_visual_entity_controls_text.after(BehaviorsSet::Advance),
            );
    }
}

#[derive(Component)]
struct VisualEntityControlsPanel;

#[derive(Component)]
struct VisualEntityCountText;

#[derive(Component, Clone, Copy, Debug)]
enum VisualControlAction {
    Add(usize),
    Remove(usize),
}

const PANEL_BG: Color = Color::srgba(0.03, 0.04, 0.05, 0.86);
const BUTTON_TEXT: Color = Color::WHITE;

fn button_color(action: VisualControlAction, pressed: bool, hovered: bool) -> Color {
    match (action, pressed, hovered) {
        (VisualControlAction::Add(_), true, _) => Color::srgb(0.10, 0.38, 0.23),
        (VisualControlAction::Add(_), false, true) => Color::srgb(0.18, 0.48, 0.30),
        (VisualControlAction::Add(_), false, false) => Color::srgb(0.14, 0.35, 0.22),
        (VisualControlAction::Remove(_), true, _) => Color::srgb(0.36, 0.12, 0.10),
        (VisualControlAction::Remove(_), false, true) => Color::srgb(0.52, 0.18, 0.15),
        (VisualControlAction::Remove(_), false, false) => Color::srgb(0.42, 0.14, 0.12),
    }
}

fn button_label(action: VisualControlAction) -> String {
    match action {
        VisualControlAction::Add(amount) => format!("+{}", compact_amount(amount)),
        VisualControlAction::Remove(amount) => format!("-{}", compact_amount(amount)),
    }
}

fn compact_amount(amount: usize) -> String {
    if amount >= 1000 && amount.is_multiple_of(1000) {
        format!("{}k", amount / 1000)
    } else {
        amount.to_string()
    }
}

fn control_button(action: VisualControlAction) -> impl Bundle {
    (
        Button,
        Hovered::default(),
        Node {
            width: Val::Px(110.0),
            height: Val::Px(38.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BorderColor::all(Color::srgba(0.0, 0.0, 0.0, 0.35)),
        BackgroundColor(button_color(action, false, false)),
        action,
        children![(
            Text::new(button_label(action)),
            TextFont {
                font_size: FontSize::Px(16.0),
                ..default()
            },
            TextColor(BUTTON_TEXT),
        )],
    )
}

fn setup_visual_entity_controls(mut commands: Commands, config: Res<config::BenchConfig>) {
    commands.spawn((
        Camera2d,
        Camera {
            order: 1,
            clear_color: bevy::camera::ClearColorConfig::None,
            ..default()
        },
        IsDefaultUiCamera,
    ));

    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(12.0),
                top: Val::Px(12.0),
                width: Val::Px(252.0),
                padding: UiRect::all(Val::Px(12.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(10.0),
                ..default()
            },
            BackgroundColor(PANEL_BG),
            VisualEntityControlsPanel,
        ))
        .with_children(|parent| {
            parent.spawn((
                Text::new("Stress controls"),
                TextFont {
                    font_size: FontSize::Px(18.0),
                    ..default()
                },
                TextColor(Color::WHITE),
            ));

            parent.spawn((
                Text::new(format!("Cubes: {}", config.entities)),
                TextFont {
                    font_size: FontSize::Px(15.0),
                    ..default()
                },
                TextColor(Color::srgb(0.92, 0.94, 0.96)),
                VisualEntityCountText,
            ));

            parent
                .spawn(Node {
                    display: Display::Flex,
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(8.0),
                    ..default()
                })
                .with_children(|row| {
                    row.spawn(control_button(VisualControlAction::Add(1000)));
                    row.spawn(control_button(VisualControlAction::Remove(1000)));
                });

            parent
                .spawn(Node {
                    display: Display::Flex,
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(8.0),
                    ..default()
                })
                .with_children(|row| {
                    row.spawn(control_button(VisualControlAction::Add(10_000)));
                    row.spawn(control_button(VisualControlAction::Remove(10_000)));
                });

            parent
                .spawn(Node {
                    display: Display::Flex,
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(8.0),
                    ..default()
                })
                .with_children(|row| {
                    row.spawn(control_button(VisualControlAction::Add(100)));
                    row.spawn(control_button(VisualControlAction::Remove(100)));
                });
        });
}

#[allow(clippy::type_complexity)]
fn update_visual_entity_controls(
    mut commands: Commands,
    mut buttons: Query<
        (
            Option<Ref<Pressed>>,
            &Hovered,
            &VisualControlAction,
            &mut BackgroundColor,
        ),
        With<Button>,
    >,
) {
    for (pressed, hovered, action, mut color) in &mut buttons {
        *color = button_color(*action, pressed.is_some(), hovered.0).into();

        if !pressed.is_some_and(|pressed| pressed.is_added()) {
            continue;
        }

        match *action {
            VisualControlAction::Add(amount) => {
                commands.queue(move |world: &mut World| {
                    scene::add_visual_entities(world, amount);
                });
            }
            VisualControlAction::Remove(amount) => {
                commands.queue(move |world: &mut World| {
                    scene::remove_visual_entities(world, amount);
                });
            }
        }
    }
}

fn refresh_visual_entity_controls_text(
    population: Res<scene::VisualPopulation>,
    semantic_components: Res<bevy_semantics::SemanticComponents>,
    activity: Query<(&Plan, Option<&behaviors::ActiveBehaviors>), With<scene::DemoCube>>,
    mut text_query: Query<&mut Text, With<VisualEntityCountText>>,
) {
    let mut active_plans = 0usize;
    let mut animating_cubes = 0usize;
    let mut active_entries = 0usize;
    for (plan, active) in &activity {
        active_plans += usize::from(plan.state().is_active());
        if let Some(active) = active {
            let count = active.len() as usize;
            animating_cubes += usize::from(count > 0);
            active_entries += count;
        }
    }

    if let Ok(mut text) = text_query.single_mut() {
        text.0 = format!(
            "Cubes: {}\nActive plans: {active_plans}\nAnimating cubes: {animating_cubes}\nActive behavior entries: {active_entries}\nSemantic behavior kinds: {}",
            population.len(),
            semantic_components.len()
        );
    }
}

#[allow(clippy::type_complexity)]
fn extract_instance_colors(
    color_buffer: Extract<Res<scene::InstanceColorBuffer>>,
    tints: Extract<Query<(&MeshTag, &behaviors::Tint), With<scene::DemoCube>>>,
    changed_tints: Extract<
        Query<(&MeshTag, &behaviors::Tint), (With<scene::DemoCube>, Changed<behaviors::Tint>)>,
    >,
    mut extracted: ResMut<ExtractedInstanceColors>,
) {
    let handle_changed = extracted.handle.as_ref() != Some(&color_buffer.handle);
    let len_changed = extracted.colors.len() != color_buffer.len;
    let full_sync = handle_changed || len_changed;

    extracted.handle = Some(color_buffer.handle.clone());
    extracted.dirty_chunks.clear();

    if full_sync {
        extracted.colors.resize(color_buffer.len, [0.0; 4]);
        mark_dirty_range(&mut extracted.dirty_chunks, 0, color_buffer.len);

        for (mesh_tag, tint) in &tints {
            if let Some(slot) = extracted.colors.get_mut(mesh_tag.value as usize) {
                *slot = tint.current_linear();
            }
        }

        return;
    }

    for (mesh_tag, tint) in &changed_tints {
        let slot_index = mesh_tag.value as usize;
        if let Some(slot) = extracted.colors.get_mut(mesh_tag.value as usize) {
            *slot = tint.current_linear();
            mark_dirty_slot(&mut extracted.dirty_chunks, slot_index);
        }
    }

    extracted.dirty_chunks.sort_unstable();
    extracted.dirty_chunks.dedup();
}

fn sync_instance_colors(
    mut extracted: ResMut<ExtractedInstanceColors>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    render_queue: Res<RenderQueue>,
) {
    let Some(handle) = extracted.handle.clone() else {
        return;
    };
    let Some(buffer) = buffers.get(&handle) else {
        return;
    };

    let buffer_len = (buffer.buffer.size() as usize) / std::mem::size_of::<[f32; 4]>();
    let write_len = extracted.colors.len().min(buffer_len);
    if write_len == 0 || extracted.dirty_chunks.is_empty() {
        return;
    }

    let color_size = std::mem::size_of::<[f32; 4]>();
    let dirty_chunks = std::mem::take(&mut extracted.dirty_chunks);
    for chunk in dirty_chunks {
        let start = chunk * INSTANCE_COLOR_CHUNK_LEN;
        if start >= write_len {
            continue;
        }

        let end = (start + INSTANCE_COLOR_CHUNK_LEN).min(write_len);
        render_queue.write_buffer(
            &buffer.buffer,
            (start * color_size) as u64,
            bytemuck::cast_slice(&extracted.colors[start..end]),
        );
    }
}

fn mark_dirty_slot(dirty_chunks: &mut Vec<usize>, slot: usize) {
    dirty_chunks.push(slot / INSTANCE_COLOR_CHUNK_LEN);
}

fn mark_dirty_range(dirty_chunks: &mut Vec<usize>, start: usize, end: usize) {
    if start >= end {
        return;
    }

    let first = start / INSTANCE_COLOR_CHUNK_LEN;
    let last = end.div_ceil(INSTANCE_COLOR_CHUNK_LEN);
    dirty_chunks.extend(first..last);
}

pub(crate) fn run() {
    behaviors::verify_semantic_identities();

    let config = config::BenchConfig::from_env_with_default_entities(
        "cargo run -p bevy_behaviors --example stress",
        scene::VISUAL_ENTITY_COUNT,
    );

    let mut app = App::new();
    app.insert_resource(config)
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "bevy_behaviors stress demo".into(),
                resolution: (1600, 1000).into(),
                resizable: true,
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            StressShaderPlugin,
            InstanceColorSyncPlugin,
            FreeCameraPlugin,
            VisualEntityControlsPlugin,
            MaterialPlugin::<scene::VisualMaterial>::default(),
        ))
        .add_plugins(FpsOverlayPlugin::default())
        .add_plugins(BehaviorsPlugin)
        .add_systems(Startup, scene::setup_scene)
        .add_systems(
            PostUpdate,
            scene::restart_visual_plans.after(BehaviorsSet::Advance),
        )
        .add_systems(
            Update,
            (
                behaviors::refresh_active_behaviors,
                ApplyDeferred,
                behaviors::update_active_behaviors,
            )
                .chain(),
        );

    behaviors::register_visual_semantics(&mut app);
    app.run();
}
