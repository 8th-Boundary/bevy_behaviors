use bevy::{
    asset::embedded_asset,
    camera_controller::free_camera::FreeCameraPlugin,
    dev_tools::fps_overlay::FpsOverlayPlugin,
    mesh::MeshTag,
    pbr::MaterialPlugin,
    prelude::*,
    render::{
        render_asset::RenderAssets, renderer::RenderQueue, storage::GpuShaderStorageBuffer,
        Extract, ExtractSchedule, RenderApp,
    },
};
use bevy_behaviors::prelude::*;
use bevy_ecs::schedule::IntoScheduleConfigs;

#[path = "../basic/behaviors.rs"]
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

impl Plugin for InstanceColorSyncPlugin {
    fn build(&self, app: &mut App) {
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };

        render_app.add_systems(ExtractSchedule, sync_instance_colors);
    }
}

struct VisualEntityControlsPlugin;

impl Plugin for VisualEntityControlsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup_visual_entity_controls)
            .add_systems(PostStartup, scene::seed_visual_population)
            .add_systems(Update, update_visual_entity_controls)
            .add_systems(PostUpdate, refresh_visual_entity_controls_text);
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

fn button_color(action: VisualControlAction, interaction: Interaction) -> Color {
    match (action, interaction) {
        (VisualControlAction::Add(_), Interaction::Pressed) => Color::srgb(0.10, 0.38, 0.23),
        (VisualControlAction::Add(_), Interaction::Hovered) => Color::srgb(0.18, 0.48, 0.30),
        (VisualControlAction::Add(_), Interaction::None) => Color::srgb(0.14, 0.35, 0.22),
        (VisualControlAction::Remove(_), Interaction::Pressed) => Color::srgb(0.36, 0.12, 0.10),
        (VisualControlAction::Remove(_), Interaction::Hovered) => Color::srgb(0.52, 0.18, 0.15),
        (VisualControlAction::Remove(_), Interaction::None) => Color::srgb(0.42, 0.14, 0.12),
    }
}

fn button_label(action: VisualControlAction) -> String {
    match action {
        VisualControlAction::Add(amount) => format!("+{amount}"),
        VisualControlAction::Remove(amount) => format!("-{amount}"),
    }
}

fn control_button(action: VisualControlAction) -> impl Bundle {
    (
        Button,
        Node {
            width: Val::Px(110.0),
            height: Val::Px(38.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BorderColor::all(Color::srgba(0.0, 0.0, 0.0, 0.35)),
        BackgroundColor(button_color(action, Interaction::None)),
        action,
        children![(
            Text::new(button_label(action)),
            TextFont {
                font_size: 16.0,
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
                left: Val::Px(12.0),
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
                    font_size: 18.0,
                    ..default()
                },
                TextColor(Color::WHITE),
            ));

            parent.spawn((
                Text::new(format!("Active cubes: {}", config.entities)),
                TextFont {
                    font_size: 15.0,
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
                    row.spawn(control_button(VisualControlAction::Add(100)));
                    row.spawn(control_button(VisualControlAction::Remove(100)));
                });
        });
}

#[allow(clippy::type_complexity)]
fn update_visual_entity_controls(
    mut commands: Commands,
    mut buttons: Query<
        (&Interaction, &VisualControlAction, &mut BackgroundColor),
        (Changed<Interaction>, With<Button>),
    >,
) {
    for (interaction, action, mut color) in &mut buttons {
        *color = button_color(*action, *interaction).into();

        if *interaction != Interaction::Pressed {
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
    mut text_query: Query<&mut Text, With<VisualEntityCountText>>,
) {
    if let Ok(mut text) = text_query.single_mut() {
        text.0 = format!("Active cubes: {}", population.len());
    }
}

fn sync_instance_colors(
    color_buffer: Extract<Res<scene::InstanceColorBuffer>>,
    tints: Extract<Query<(&MeshTag, &behaviors::Tint), With<scene::DemoCube>>>,
    mut staging: Local<Vec<[f32; 4]>>,
    buffers: Res<RenderAssets<GpuShaderStorageBuffer>>,
    render_queue: Res<RenderQueue>,
) {
    let Some(buffer) = buffers.get(&color_buffer.handle) else {
        return;
    };

    if staging.len() != color_buffer.len {
        staging.resize(color_buffer.len, [0.0; 4]);
    }

    for (mesh_tag, tint) in &tints {
        let linear = tint.current.to_linear();
        if let Some(slot) = staging.get_mut(mesh_tag.0 as usize) {
            *slot = [linear.red, linear.green, linear.blue, linear.alpha];
        }
    }

    let buffer_len = (buffer.buffer.size() as usize) / std::mem::size_of::<[f32; 4]>();
    let write_len = color_buffer.len.min(buffer_len);
    if write_len == 0 {
        return;
    }

    render_queue.write_buffer(
        &buffer.buffer,
        0,
        bytemuck::cast_slice(&staging[..write_len]),
    );
}

pub(crate) fn run() {
    let config = config::BenchConfig::from_env_with_default_entities(
        "cargo run -p bevy_behaviors --example stress",
        scene::VISUAL_ENTITY_COUNT,
    );

    App::new()
        .insert_resource(config)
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
        .add_systems(Update, behaviors::update_all_behaviors)
        .run();
}
