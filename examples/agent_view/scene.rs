//! A single batched mesh: four vertices per simulated agent, no render entities per agent.
use super::*;
use bevy::{
    asset::embedded_asset,
    camera::{visibility::NoFrustumCulling, ClearColorConfig},
    camera_controller::free_camera::{FreeCamera, FreeCameraState, VerticalMovementAxis},
    material::OpaqueRendererMethod,
    mesh::Indices,
    pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin},
    picking::hover::Hovered,
    reflect::TypePath,
    render::{
        render_resource::{AsBindGroup, PrimitiveTopology},
        storage::ShaderBuffer,
        view::screenshot::{save_to_disk, Screenshot},
        Render, RenderApp, RenderSystems,
    },
    shader::ShaderRef,
    ui::Pressed,
    ui_widgets::{
        observe, slider_self_update, Button, Slider, SliderPrecision, SliderRange, SliderStep,
        SliderThumb, SliderValue, TrackClick,
    },
};
use bevy_tasks::{ComputeTaskPool, ParallelSliceMut};
use std::sync::{Arc, Mutex};

#[derive(Resource)]
pub(super) struct ViewMesh {
    states: Handle<ShaderBuffer>,
}

#[derive(Component)]
pub(super) struct MenuEntity;
#[derive(Clone, Copy, Component)]
pub(super) enum MenuChoice {
    Capacity,
    Initial,
    Resources,
    Speed,
    Color1,
    Color2,
    Start,
}

fn menu_text(choice: MenuChoice, config: &Config) -> String {
    match choice {
        MenuChoice::Capacity => format!("Population cap: {}", config.agents),
        MenuChoice::Initial => format!("Starting agents: {}", config.initial_agents),
        MenuChoice::Resources => format!("Resource nodes: {}", config.resource_nodes),
        MenuChoice::Speed => format!("Movement speed: {:.0}", config.speed),
        MenuChoice::Color1 => "Change faction 1 color".into(),
        MenuChoice::Color2 => "Change faction 2 color".into(),
        MenuChoice::Start => "START SIMULATION".into(),
    }
}

pub(super) fn setup_menu(mut commands: Commands, config: Res<Config>) {
    commands.spawn((Camera2d, MenuEntity));
    commands
        .spawn((
            MenuEntity,
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgb(0.035, 0.05, 0.055)),
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(8.0),
                    padding: UiRect::all(Val::Px(20.0)),
                    ..default()
                },
                BackgroundColor(Color::srgb(0.08, 0.10, 0.12)),
            ))
            .with_children(|panel| {
                panel.spawn(label("SIMULATION SETTINGS"));
                panel.spawn(label("Click a setting to cycle its value; Enter starts."));
                for choice in [
                    MenuChoice::Capacity,
                    MenuChoice::Initial,
                    MenuChoice::Resources,
                    MenuChoice::Speed,
                    MenuChoice::Color1,
                    MenuChoice::Color2,
                    MenuChoice::Start,
                ] {
                    panel
                        .spawn((
                            Button,
                            Hovered::default(),
                            choice,
                            Node {
                                padding: UiRect::all(Val::Px(8.0)),
                                min_width: Val::Px(340.0),
                                ..default()
                            },
                            BackgroundColor(Color::srgb(0.17, 0.22, 0.27)),
                        ))
                        .with_children(|button| {
                            button.spawn((label(menu_text(choice, &config)), MenuValue(choice)));
                        });
                }
                panel.spawn(label("2 factions | 2 settlements each | 960 x 960 map"));
            });
        });
}

#[derive(Component)]
pub(super) struct MenuValue(MenuChoice);

pub(super) fn menu_controls(
    mut config: ResMut<Config>,
    mut launch: ResMut<Launch>,
    keyboard: Option<Res<ButtonInput<KeyCode>>>,
    mut buttons: Query<(Option<Ref<Pressed>>, &MenuChoice, &mut BackgroundColor), With<Button>>,
    mut labels: Query<(&MenuValue, &mut Text)>,
) {
    const COLORS: [[f32; 4]; 5] = [
        [0.08, 0.65, 1.0, 1.0],
        [1.0, 0.25, 0.20, 1.0],
        [0.20, 0.9, 0.35, 1.0],
        [0.95, 0.75, 0.08, 1.0],
        [0.75, 0.32, 0.95, 1.0],
    ];
    if keyboard.is_some_and(|keys| keys.just_pressed(KeyCode::Enter)) {
        launch.0 = LaunchPhase::Starting;
    }
    for (pressed, choice, _) in &mut buttons {
        if !pressed.is_some_and(|p| p.is_added()) {
            continue;
        }
        match *choice {
            MenuChoice::Capacity => {
                config.agents = match config.agents {
                    0..=10_000 => 50_000,
                    10_001..=50_000 => 500_000,
                    _ => 10_000,
                };
                config.initial_agents = config.initial_agents.min(config.agents);
            }
            MenuChoice::Initial => {
                config.initial_agents = match config.initial_agents {
                    0..=500 => 2_000,
                    501..=2_000 => 10_000,
                    _ => 500,
                }
                .min(config.agents);
            }
            MenuChoice::Resources => {
                config.resource_nodes = match config.resource_nodes {
                    16 => 32,
                    32 => 64,
                    _ => 16,
                }
            }
            MenuChoice::Speed => {
                config.speed = if config.speed < 10.0 {
                    10.0
                } else if config.speed < 40.0 {
                    40.0
                } else {
                    4.0
                }
            }
            MenuChoice::Color1 | MenuChoice::Color2 => {
                let index = usize::from(matches!(choice, MenuChoice::Color2));
                let current = COLORS
                    .iter()
                    .position(|c| *c == config.faction_colors[index])
                    .unwrap_or(0);
                let mut next = (current + 1) % COLORS.len();
                if COLORS[next] == config.faction_colors[1 - index] {
                    next = (next + 1) % COLORS.len();
                }
                config.faction_colors[index] = COLORS[next];
            }
            MenuChoice::Start => launch.0 = LaunchPhase::Starting,
        }
    }
    for (_, choice, mut background) in &mut buttons {
        let index = match choice {
            MenuChoice::Color1 => Some(0),
            MenuChoice::Color2 => Some(1),
            _ => None,
        };
        if let Some(index) = index {
            let color = config.faction_colors[index];
            let next = Color::srgba(color[0], color[1], color[2], color[3]);
            if background.0 != next {
                background.0 = next;
            }
        }
    }
    if config.is_changed() {
        for (value, mut text) in &mut labels {
            text.0 = menu_text(value.0, &config);
        }
    }
}

pub(super) fn finish_menu(
    mut commands: Commands,
    entities: Query<Entity, With<MenuEntity>>,
    mut launch: ResMut<Launch>,
) {
    for entity in &entities {
        commands.entity(entity).despawn();
    }
    launch.0 = LaunchPhase::Running;
}

type AgentMaterial = ExtendedMaterial<StandardMaterial, AgentExtension>;

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
pub(super) struct AgentExtension {
    #[storage(100, read_only)]
    states: Handle<ShaderBuffer>,
}

impl MaterialExtension for AgentExtension {
    fn vertex_shader() -> ShaderRef {
        "embedded://agent_view/scene.wesl".into()
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}

pub(super) struct AgentRenderPlugin;

#[derive(Resource, Clone)]
pub(super) struct RenderTiming {
    state: Arc<Mutex<RenderTimingState>>,
    agents: usize,
}

#[derive(Default)]
struct RenderTimingState {
    frame_start: Option<Instant>,
    window_start: Option<Instant>,
    current: StageAggregate,
    last: Option<StageAggregate>,
}

fn render_start(timing: Res<RenderTiming>) {
    let mut state = timing
        .state
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    state.frame_start = Some(Instant::now());
}

fn render_end(timing: Res<RenderTiming>) {
    let now = Instant::now();
    let mut state = timing
        .state
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if let Some(start) = state.frame_start.take() {
        state.current.record(
            now.duration_since(start).as_secs_f64() * 1000.0,
            timing.agents,
        );
        let window_start = *state.window_start.get_or_insert(now);
        if now.duration_since(window_start).as_secs_f64() >= 1.0 {
            state.last = Some(state.current);
            state.current = StageAggregate::default();
            state.window_start = Some(now);
        }
    }
}

impl Plugin for AgentRenderPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "examples/agent_view", "scene.wesl");
        app.add_plugins(MaterialPlugin::<AgentMaterial>::default());
        let timing = RenderTiming {
            state: Arc::new(Mutex::new(RenderTimingState::default())),
            agents: app.world().resource::<Config>().agents,
        };
        app.insert_resource(timing.clone());
        app.sub_app_mut(RenderApp)
            .insert_resource(timing)
            .add_systems(
                Render,
                (
                    render_start.before(RenderSystems::ExtractCommands),
                    render_end.after(RenderSystems::PostCleanup),
                ),
            );
    }
}

#[derive(Component)]
pub(super) struct MetricsText;
#[derive(Component)]
pub(super) struct SummaryText;
#[derive(Component)]
pub(super) struct LegendPanel;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Panel {
    Factions,
    Economy,
    Military,
    Timing,
    Legend,
}
#[derive(Resource, Default)]
pub(super) struct PanelState {
    active: Option<Panel>,
}
#[derive(Component)]
pub(super) struct PanelButton(Option<Panel>);

#[derive(Component)]
pub(super) struct SpeedSlider;
#[derive(Component)]
pub(super) struct SpeedThumb;
#[derive(Component)]
pub(super) struct SpeedButton(f32);
#[derive(Component)]
pub(super) struct SpeedLabel;

pub(super) fn speed_controls(
    mut commands: Commands,
    mut speed: ResMut<SimulationSpeed>,
    mut virtual_time: ResMut<Time<Virtual>>,
    sliders: Query<(Entity, Ref<SliderValue>), With<SpeedSlider>>,
    buttons: Query<(Option<Ref<Pressed>>, &SpeedButton), With<Button>>,
    mut thumbs: Query<&mut Node, With<SpeedThumb>>,
    mut labels: Query<&mut Text, With<SpeedLabel>>,
) {
    let Ok((slider, value)) = sliders.single() else {
        return;
    };
    let mut requested = value.is_changed().then_some(value.0.clamp(0.0, 10.0));
    for (pressed, button) in &buttons {
        if pressed.is_some_and(|p| p.is_added()) {
            requested = Some(button.0);
        }
    }
    if let Some(requested) = requested {
        if (speed.0 - requested).abs() > f32::EPSILON {
            speed.0 = requested;
            virtual_time.set_relative_speed(requested);
        }
        if (value.0 - requested).abs() > f32::EPSILON {
            commands.entity(slider).insert(SliderValue(requested));
        }
    }
    if speed.is_changed() || value.is_changed() {
        for mut thumb in &mut thumbs {
            thumb.left = Val::Percent(speed.0 * 10.0);
        }
        for mut text in &mut labels {
            text.0 = format!("{:.1}x", speed.0);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum FactionView {
    #[default]
    Jobs,
    Settlements,
}
#[derive(Resource, Default)]
pub(super) struct FactionViews([FactionView; 2]);
#[derive(Component)]
pub(super) struct FactionBoard;
#[derive(Component)]
pub(super) struct FactionViewButton(usize, FactionView);
#[derive(Component)]
pub(super) struct FactionViewBody(usize, FactionView);
#[derive(Component)]
pub(super) struct FactionJobValue(usize, usize);
#[derive(Component)]
pub(super) struct SettlementText(usize, usize);

const JOB_NAMES: [&str; 10] = [
    "Woodcutter",
    "Farmer",
    "Miner",
    "Transport",
    "Refiner",
    "Builder",
    "Forester",
    "Guard",
    "Recon",
    "Raider",
];

fn label(text: impl Into<String>) -> impl Bundle {
    (
        Text::new(text),
        TextFont {
            font_size: FontSize::Px(14.0),
            ..default()
        },
        TextColor(Color::WHITE),
    )
}

fn faction_card(parent: &mut ChildSpawnerCommands, faction: usize, color: [f32; 4]) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            width: Val::Px(340.0),
            row_gap: Val::Px(4.0),
            padding: UiRect::all(Val::Px(6.0)),
            ..default()
        })
        .with_children(|card| {
            card.spawn(Node {
                column_gap: Val::Px(6.0),
                ..default()
            })
            .with_children(|row| {
                row.spawn((
                    Node {
                        width: Val::Px(14.0),
                        height: Val::Px(14.0),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(color[0], color[1], color[2], color[3])),
                ));
                row.spawn(label(if faction == 0 {
                    "FACTION 1"
                } else {
                    "FACTION 2"
                }));
            });
            card.spawn(Node {
                column_gap: Val::Px(4.0),
                ..default()
            })
            .with_children(|buttons| {
                for (name, view) in [
                    ("Jobs", FactionView::Jobs),
                    ("Settlements", FactionView::Settlements),
                ] {
                    buttons.spawn((
                        Button,
                        Hovered::default(),
                        FactionViewButton(faction, view),
                        Node {
                            padding: UiRect::axes(Val::Px(7.0), Val::Px(3.0)),
                            ..default()
                        },
                        BackgroundColor(Color::srgb(0.14, 0.17, 0.22)),
                        children![label(name)],
                    ));
                }
            });
            card.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    ..default()
                },
                FactionViewBody(faction, FactionView::Jobs),
            ))
            .with_children(|table| {
                for (job, name) in JOB_NAMES.iter().enumerate() {
                    table
                        .spawn(Node {
                            column_gap: Val::Px(10.0),
                            ..default()
                        })
                        .with_children(|row| {
                            row.spawn((
                                label(*name),
                                Node {
                                    width: Val::Px(155.0),
                                    ..default()
                                },
                            ));
                            row.spawn((label("0"), FactionJobValue(faction, job)));
                        });
                }
            });
            card.spawn((
                Node {
                    display: Display::None,
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(8.0),
                    ..default()
                },
                FactionViewBody(faction, FactionView::Settlements),
            ))
            .with_children(|settlements| {
                for local in 0..2 {
                    settlements.spawn((label(""), SettlementText(faction, local)));
                }
            });
        });
}

pub(super) fn faction_panel_controls(
    panel: Res<PanelState>,
    mut views: ResMut<FactionViews>,
    buttons: Query<(Option<Ref<Pressed>>, &FactionViewButton), With<Button>>,
    mut board: Query<&mut Node, (With<FactionBoard>, Without<FactionViewBody>)>,
    mut bodies: Query<(&FactionViewBody, &mut Node), Without<FactionBoard>>,
) {
    for (pressed, button) in &buttons {
        if pressed.is_some_and(|p| p.is_added()) {
            views.0[button.0] = button.1;
        }
    }
    for mut node in &mut board {
        let display = if panel.active == Some(Panel::Factions) {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
    for (body, mut node) in &mut bodies {
        let display = if views.0[body.0] == body.1 {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
}

pub(super) fn update_faction_panels(
    metrics: Res<Metrics>,
    resources: Res<Resources>,
    panel: Res<PanelState>,
    views: Res<FactionViews>,
    mut next_refresh: Local<Option<Instant>>,
    mut jobs: Query<(&FactionJobValue, &mut Text), Without<SettlementText>>,
    mut settlements: Query<(&SettlementText, &mut Text), Without<FactionJobValue>>,
) {
    if panel.active != Some(Panel::Factions) {
        return;
    }
    let now = Instant::now();
    if next_refresh.is_some_and(|deadline| now < deadline)
        && !panel.is_changed()
        && !views.is_changed()
    {
        return;
    }
    *next_refresh = Some(now + std::time::Duration::from_millis(250));
    for (value, mut text) in &mut jobs {
        text.0 = metrics.jobs[value.0][value.1].to_string();
    }
    for (value, mut text) in &mut settlements {
        let faction = if value.0 == 0 {
            Faction::Blue
        } else {
            Faction::Red
        };
        let depot = faction.depot_indices()[value.1];
        let population = resources.settlement_population(depot);
        let stock = resources.settlement_stock(depot);
        text.0 = format!("Settlement {}\nWorkers {} | soldiers {}\nWood {}  food {}  stone {}  ore {}\nLumber {}  rations {}  bricks {}\nHomes {}  barracks {}  refinery {}  forts {}\nDepot health {}",
            value.1 + 1, population[0], population[1], stock[0], stock[1], stock[2], stock[6], stock[3], stock[4], stock[5],
            resources.building_level(depot, simulation::HOME), resources.building_level(depot, simulation::BARRACKS), resources.building_level(depot, simulation::REFINERY), resources.building_level(depot, simulation::FORT), resources.durability(depot));
    }
}

fn panel_button(label: &'static str, panel: Option<Panel>) -> impl Bundle {
    (
        Button,
        Hovered::default(),
        PanelButton(panel),
        Node {
            padding: UiRect::axes(Val::Px(9.0), Val::Px(5.0)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(Color::srgb(0.14, 0.17, 0.22)),
        children![(
            Text::new(label),
            TextFont {
                font_size: FontSize::Px(14.0),
                ..default()
            },
            TextColor(Color::WHITE)
        )],
    )
}

pub(super) fn panel_controls(
    mut state: ResMut<PanelState>,
    mut buttons: Query<
        (
            Option<Ref<Pressed>>,
            &Hovered,
            &PanelButton,
            &mut BackgroundColor,
        ),
        With<Button>,
    >,
    mut detail: Query<&mut Node, (With<MetricsText>, Without<LegendPanel>)>,
    mut legend: Query<&mut Node, (With<LegendPanel>, Without<MetricsText>)>,
) {
    for (pressed, hovered, button, mut color) in &mut buttons {
        if pressed.is_some_and(|pressed| pressed.is_added()) {
            state.active = button.0;
        }
        let active = button.0.is_some() && button.0 == state.active;
        let next_color = if active {
            Color::srgb(0.16, 0.38, 0.55)
        } else if hovered.0 {
            Color::srgb(0.25, 0.29, 0.35)
        } else {
            Color::srgb(0.14, 0.17, 0.22)
        };
        if color.0 != next_color {
            color.0 = next_color;
        }
    }
    for mut node in &mut detail {
        let display = if state.active.is_some()
            && state.active != Some(Panel::Legend)
            && state.active != Some(Panel::Factions)
        {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
    for mut node in &mut legend {
        let display = if state.active == Some(Panel::Legend) {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
}

#[derive(Component)]
pub(super) struct NodeVisual(usize);
#[derive(Resource)]
pub(super) struct BuildingAssets {
    mesh: Handle<Mesh>,
    materials: [Handle<StandardMaterial>; 4],
    roof: Handle<Mesh>,
    roof_material: Handle<StandardMaterial>,
}

pub(super) fn sync_building_visuals(
    mut commands: Commands,
    resources: Res<Resources>,
    assets: Res<BuildingAssets>,
    mut visible: Local<[[u32; 4]; 4]>,
) {
    // Limit main-thread work when many builders finish in the same update.
    let mut budget = 64;
    for depot in 0..simulation::DEPOTS.len() {
        for kind in 0..4 {
            let count = resources.building_level(depot, kind);
            while visible[depot][kind] < count && budget > 0 {
                let index = visible[depot][kind];
                let position = simulation::building_position(depot, kind, index);
                commands
                    .spawn((
                        Transform::from_xyz(position.x, 0.0, position.y),
                        Visibility::default(),
                    ))
                    .with_children(|building| {
                        building.spawn((
                            Mesh3d(assets.mesh.clone()),
                            MeshMaterial3d(assets.materials[kind].clone()),
                            Transform::from_xyz(0.0, 1.5, 0.0),
                        ));
                        building.spawn((
                            Mesh3d(assets.roof.clone()),
                            MeshMaterial3d(assets.roof_material.clone()),
                            Transform::from_xyz(0.0, 3.5, 0.0)
                                .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_4)),
                        ));
                    });
                visible[depot][kind] += 1;
                budget -= 1;
            }
        }
    }
}

#[derive(Default)]
pub(super) struct SnapshotIndex {
    entities: Vec<Entity>,
    count: usize,
    dirty: bool,
}

// A small vertex-colored mesh provides broad patches of grass without a texture
// lookup or per-tile render entities.
fn ground_mesh() -> Mesh {
    const GRID: usize = 80;
    let mut positions = Vec::with_capacity((GRID + 1) * (GRID + 1));
    let mut normals = Vec::with_capacity(positions.capacity());
    let mut colors = Vec::with_capacity(positions.capacity());
    let mut indices = Vec::with_capacity(GRID * GRID * 6);
    for z in 0..=GRID {
        for x in 0..=GRID {
            let px =
                -simulation::WORLD_HALF + 2.0 * simulation::WORLD_HALF * x as f32 / GRID as f32;
            let pz =
                -simulation::WORLD_HALF + 2.0 * simulation::WORLD_HALF * z as f32 / GRID as f32;
            let variation = ((px * 0.017).sin() * (pz * 0.013).cos() * 0.55
                + ((px + pz) * 0.031).sin() * 0.25
                + (px * 0.051 - pz * 0.044).cos() * 0.20)
                * 0.035;
            positions.push([px, 0.0, pz]);
            normals.push([0.0, 1.0, 0.0]);
            colors.push(
                Color::srgb(0.24 + variation, 0.43 + variation, 0.19 + variation * 0.7)
                    .to_linear()
                    .to_f32_array(),
            );
            if x < GRID && z < GRID {
                let a = (z * (GRID + 1) + x) as u32;
                let b = a + 1;
                let c = a + GRID as u32 + 1;
                indices.extend_from_slice(&[a, c, b, b, c, c + 1]);
            }
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

pub(super) fn setup_view(
    mut commands: Commands,
    config: Res<Config>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut agent_materials: ResMut<Assets<AgentMaterial>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    resources: Res<Resources>,
    sim_speed: Res<SimulationSpeed>,
) {
    assert!(
        config.agents <= 16_777_216,
        "the 3D mesh supports at most 16,777,216 agents"
    );
    let mut colors = Vec::with_capacity(config.agents * 4);
    let mut indices = Vec::with_capacity(config.agents * 12);
    let mut positions = vec![[0.0; 3]; config.agents * 4];
    let mut uv = Vec::with_capacity(config.agents * 4);
    let states = buffers.add(ShaderBuffer::new(
        vec![[0.0, -10_000.0, 0.0, simulation::DEAD as f32]; config.agents],
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    ));
    let view = ViewMesh {
        states: states.clone(),
    };
    for id in 0..config.agents {
        let faction = simulation::faction_for(id as u32).index();
        let color = config.faction_colors[faction];
        colors.extend_from_slice(&[color; 4]);
        write_agent(&mut positions, id as u32);
        uv.extend_from_slice(&[[id as f32, 0.0]; 4]);
        let base = (id * 4) as u32;
        // A tetrahedron: three side faces and a base.
        indices.extend_from_slice(&[
            base,
            base + 1,
            base + 3,
            base + 1,
            base + 2,
            base + 3,
            base + 2,
            base,
            base + 3,
            base,
            base + 2,
            base + 1,
        ]);
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    mesh.insert_indices(Indices::U32(indices));
    let handle = meshes.add(mesh);
    let material = agent_materials.add(AgentMaterial {
        base: StandardMaterial {
            unlit: true,
            cull_mode: None,
            opaque_render_method: OpaqueRendererMethod::Forward,
            ..default()
        },
        extension: AgentExtension { states },
    });
    commands.spawn((Mesh3d(handle), MeshMaterial3d(material), NoFrustumCulling));

    let ground = meshes.add(ground_mesh());
    let ground_material = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        unlit: true,
        ..default()
    });
    commands.spawn((
        Mesh3d(ground),
        MeshMaterial3d(ground_material),
        Transform::from_xyz(0.0, -0.04, 0.0),
    ));
    // Terrain obstacles use exactly these water bounds too.
    let water = materials.add(StandardMaterial {
        base_color: Color::srgb(0.12, 0.45, 0.66),
        unlit: true,
        ..default()
    });
    let shore = materials.add(StandardMaterial {
        base_color: Color::srgb(0.64, 0.61, 0.40),
        unlit: true,
        ..default()
    });
    let lake_mesh = meshes.add(Circle::new(1.0).mesh().resolution(48));
    for (min, max) in simulation::LAKES {
        let size = max - min;
        let center = (min + max) * 0.5;
        let rotation = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
        commands.spawn((
            Mesh3d(lake_mesh.clone()),
            MeshMaterial3d(shore.clone()),
            Transform::from_xyz(center.x, -0.025, center.y)
                .with_rotation(rotation)
                .with_scale(Vec3::new(size.x * 0.5 + 2.0, size.y * 0.5 + 2.0, 1.0)),
        ));
        commands.spawn((
            Mesh3d(lake_mesh.clone()),
            MeshMaterial3d(water.clone()),
            Transform::from_xyz(center.x, -0.01, center.y)
                .with_rotation(rotation)
                .with_scale(Vec3::new(size.x * 0.5, size.y * 0.5, 1.0)),
        ));
    }
    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.9, 0.95, 1.0),
        brightness: 250.0,
        ..default()
    });
    commands.spawn((
        DirectionalLight {
            illuminance: 16_000.0,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(-10.0, 20.0, 8.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    let trunk = meshes.add(Cylinder::new(0.55, 3.0));
    let canopy = meshes.add(Cone::new(2.4, 5.5).mesh().resolution(7));
    let rock = meshes.add(Sphere::new(1.0).mesh().ico(1).expect("valid rock mesh"));
    let field = meshes.add(Cuboid::new(6.0, 0.25, 6.0));
    let crops = meshes.add(Cuboid::new(0.45, 0.7, 5.3));
    let material = |materials: &mut Assets<StandardMaterial>, color: Color| {
        materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: 1.0,
            ..default()
        })
    };
    let bark = material(&mut materials, Color::srgb(0.32, 0.20, 0.11));
    let foliage = material(&mut materials, Color::srgb(0.12, 0.39, 0.13));
    let foliage_light = material(&mut materials, Color::srgb(0.22, 0.53, 0.18));
    let stone = material(&mut materials, Color::srgb(0.48, 0.50, 0.48));
    let ore = material(&mut materials, Color::srgb(0.28, 0.32, 0.37));
    let ore_vein = material(&mut materials, Color::srgb(0.76, 0.49, 0.22));
    let soil = material(&mut materials, Color::srgb(0.35, 0.25, 0.14));
    let crop = material(&mut materials, Color::srgb(0.78, 0.68, 0.24));
    for (index, node) in resources.nodes.iter().enumerate() {
        commands
            .spawn((
                Transform::from_xyz(node.position.x, 0.0, node.position.y),
                Visibility::default(),
                NodeVisual(index),
            ))
            .with_children(|root| match node.kind {
                simulation::WOOD => {
                    for (x, z, size) in [
                        (0.0, 0.0, 1.0),
                        (-2.3, 1.0, 0.72),
                        (2.0, 1.6, 0.82),
                        (-1.1, -2.5, 0.65),
                        (2.6, -1.6, 0.70),
                    ] {
                        root.spawn((
                            Mesh3d(trunk.clone()),
                            MeshMaterial3d(bark.clone()),
                            Transform::from_xyz(x, 1.5 * size, z).with_scale(Vec3::splat(size)),
                        ));
                        root.spawn((
                            Mesh3d(canopy.clone()),
                            MeshMaterial3d(if size == 1.0 {
                                foliage.clone()
                            } else {
                                foliage_light.clone()
                            }),
                            Transform::from_xyz(x, 4.5 * size, z).with_scale(Vec3::splat(size)),
                        ));
                    }
                }
                simulation::FOOD => {
                    root.spawn((
                        Mesh3d(field.clone()),
                        MeshMaterial3d(soil.clone()),
                        Transform::from_xyz(0.0, 0.12, 0.0),
                    ));
                    for x in [-2.0, -1.0, 0.0, 1.0, 2.0] {
                        root.spawn((
                            Mesh3d(crops.clone()),
                            MeshMaterial3d(crop.clone()),
                            Transform::from_xyz(x, 0.55, 0.0),
                        ));
                    }
                }
                kind => {
                    root.spawn((
                        Mesh3d(rock.clone()),
                        MeshMaterial3d(if kind == simulation::METAL_ORE {
                            ore.clone()
                        } else {
                            stone.clone()
                        }),
                        Transform::from_xyz(0.0, 1.3, 0.0)
                            .with_scale(Vec3::new(3.0, 2.2, 2.3))
                            .with_rotation(Quat::from_rotation_y(index as f32)),
                    ));
                    if kind == simulation::METAL_ORE {
                        root.spawn((
                            Mesh3d(rock.clone()),
                            MeshMaterial3d(ore_vein.clone()),
                            Transform::from_xyz(1.1, 2.2, 0.3).with_scale(Vec3::new(0.7, 0.5, 0.6)),
                        ));
                    }
                }
            });
    }
    let depot_mesh = meshes.add(Cuboid::new(13.0, 6.0, 13.0));
    let depot_material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.83, 0.88, 1.0),
        unlit: true,
        ..default()
    });
    let depot_roof = meshes.add(Cone::new(9.3, 3.0).mesh().resolution(4));
    let roof_material = material(&mut materials, Color::srgb(0.46, 0.25, 0.17));
    for depot in simulation::DEPOTS {
        commands.spawn((
            Mesh3d(depot_mesh.clone()),
            MeshMaterial3d(depot_material.clone()),
            Transform::from_xyz(depot.x, 3.0, depot.y),
        ));
        commands.spawn((
            Mesh3d(depot_roof.clone()),
            MeshMaterial3d(roof_material.clone()),
            Transform::from_xyz(depot.x, 7.5, depot.y)
                .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_4)),
        ));
    }
    commands.insert_resource(BuildingAssets {
        mesh: meshes.add(Cuboid::new(2.5, 3.0, 2.5)),
        roof: meshes.add(Cone::new(1.85, 1.0).mesh().resolution(4)),
        roof_material,
        materials: [
            Color::srgb(0.40, 0.46, 0.53),
            Color::srgb(0.25, 0.85, 0.90),
            Color::srgb(0.95, 0.45, 0.20),
            Color::srgb(0.75, 0.65, 0.90),
        ]
        .map(|base_color| {
            materials.add(StandardMaterial {
                base_color,
                unlit: true,
                ..default()
            })
        }),
    });
    let beacon_mesh = meshes.add(Cylinder::new(0.9, 3.0));
    for (faction, roles) in simulation::SPAWNS.iter().enumerate() {
        for sites in roles.iter() {
            let color = config.faction_colors[faction];
            let material = materials.add(StandardMaterial {
                base_color: Color::srgb(color[0], color[1], color[2]),
                unlit: true,
                ..default()
            });
            for site in sites {
                commands.spawn((
                    Mesh3d(beacon_mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    Transform::from_xyz(site.x, 1.5, site.y),
                ));
            }
        }
    }
    commands.insert_resource(ClearColor(Color::srgb(0.50, 0.72, 0.90)));
    let camera = camera_view(config.view);
    commands.spawn((
        Camera3d::default(),
        camera,
        Projection::Perspective(PerspectiveProjection {
            far: simulation::WORLD_HALF * 8.0,
            ..default()
        }),
        FreeCamera {
            walk_speed: 24.0,
            run_speed: 180.0,
            scroll_factor: 0.15,
            key_up: KeyCode::Space,
            key_down: KeyCode::ControlLeft,
            key_snap_reverse: KeyCode::AltLeft,
            vertical_movement_axis: VerticalMovementAxis::Local,
            mouse_key_cursor_grab: MouseButton::Right,
            ..default()
        },
    ));
    // A separate UI camera keeps the legend visible over the 3D scene.
    commands.spawn((
        Camera2d,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::None,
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
                padding: UiRect::all(Val::Px(10.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.015, 0.02, 0.035, 0.88)),
        ))
        .with_children(|root| {
            root.spawn((
                Text::new("Starting simulation..."),
                TextFont {
                    font_size: FontSize::Px(14.0),
                    ..default()
                },
                TextColor(Color::WHITE),
                SummaryText,
            ));
            root.spawn(Node {
                display: Display::Flex,
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                ..default()
            })
            .with_children(|row| {
                row.spawn(label("Simulation"));
                for (text, value) in [("0x", 0.0), ("1x", 1.0), ("10x", 10.0)] {
                    row.spawn((
                        Button,
                        Hovered::default(),
                        SpeedButton(value),
                        Node {
                            padding: UiRect::axes(Val::Px(7.0), Val::Px(3.0)),
                            ..default()
                        },
                        BackgroundColor(Color::srgb(0.14, 0.17, 0.22)),
                        children![label(text)],
                    ));
                }
                row.spawn((
                    SpeedSlider,
                    Hovered::default(),
                    Slider {
                        track_click: TrackClick::Snap,
                        ..default()
                    },
                    SliderValue(sim_speed.0),
                    SliderRange::new(0.0, 10.0),
                    SliderStep(0.1),
                    SliderPrecision(1),
                    Node {
                        width: Val::Px(150.0),
                        height: Val::Px(16.0),
                        position_type: PositionType::Relative,
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.22, 0.27, 0.32)),
                    observe(slider_self_update),
                ))
                .with_children(|track| {
                    track
                        .spawn(Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(0.0),
                            right: Val::Px(12.0),
                            top: Val::Px(0.0),
                            bottom: Val::Px(0.0),
                            ..default()
                        })
                        .with_children(|lane| {
                            lane.spawn((
                                SpeedThumb,
                                SliderThumb,
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Percent(sim_speed.0 * 10.0),
                                    width: Val::Px(12.0),
                                    height: Val::Px(16.0),
                                    ..default()
                                },
                                BackgroundColor(Color::srgb(0.65, 0.82, 0.95)),
                            ));
                        });
                });
                row.spawn((label(format!("{:.1}x", sim_speed.0)), SpeedLabel));
            });
            root.spawn(Node {
                display: Display::Flex,
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(5.0),
                ..default()
            })
            .with_children(|row| {
                row.spawn(panel_button("Factions", Some(Panel::Factions)));
                row.spawn(panel_button("Economy", Some(Panel::Economy)));
                row.spawn(panel_button("Military", Some(Panel::Military)));
                row.spawn(panel_button("Timing", Some(Panel::Timing)));
                row.spawn(panel_button("Color key", Some(Panel::Legend)));
                row.spawn(panel_button("Hide", None));
            });
            root.spawn((
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(14.0),
                    ..default()
                },
                TextColor(Color::WHITE),
                Node {
                    display: Display::None,
                    ..default()
                },
                MetricsText,
            ));
            root.spawn((
                Node {
                    display: Display::None,
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(12.0),
                    ..default()
                },
                FactionBoard,
            ))
            .with_children(|board| {
                faction_card(board, 0, config.faction_colors[0]);
                faction_card(board, 1, config.faction_colors[1]);
            });
            root.spawn((
                Node {
                    display: Display::None,
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(3.0),
                    ..default()
                },
                LegendPanel,
            ))
            .with_children(|legend| {
                for (label, color) in [
                    (
                        "Faction 1 (top)",
                        Color::srgba(
                            config.faction_colors[0][0],
                            config.faction_colors[0][1],
                            config.faction_colors[0][2],
                            1.0,
                        ),
                    ),
                    (
                        "Faction 2 (top)",
                        Color::srgba(
                            config.faction_colors[1][0],
                            config.faction_colors[1][1],
                            config.faction_colors[1][2],
                            1.0,
                        ),
                    ),
                    ("Woodcutter (base)", Color::srgb(0.65, 0.35, 0.12)),
                    ("Farmer (base)", Color::srgb(0.22, 0.78, 0.25)),
                    ("Miner (base)", Color::srgb(0.70, 0.70, 0.72)),
                    ("Transport (base)", Color::srgb(1.0, 0.82, 0.18)),
                    ("Refiner (base)", Color::srgb(0.72, 0.35, 0.86)),
                    ("Builder (base)", Color::srgb(1.0, 0.50, 0.15)),
                    ("Forester (base)", Color::srgb(0.10, 0.46, 0.20)),
                    ("Guard (base)", Color::srgb(0.30, 0.38, 0.80)),
                    ("Recon (base)", Color::srgb(0.18, 0.88, 0.85)),
                    ("Raider (base)", Color::srgb(0.90, 0.12, 0.22)),
                    ("Wood: trees", Color::srgb(0.12, 0.39, 0.13)),
                    ("Food: crops", Color::srgb(0.78, 0.68, 0.24)),
                    ("Stone: gray rocks", Color::srgb(0.48, 0.50, 0.48)),
                    ("Metal ore: dark rocks", Color::srgb(0.76, 0.49, 0.22)),
                    ("Water: impassable", Color::srgb(0.12, 0.45, 0.66)),
                    ("Home", Color::srgb(0.25, 0.85, 0.90)),
                    ("Barracks", Color::srgb(0.95, 0.45, 0.20)),
                    ("Refinery", Color::srgb(0.75, 0.65, 0.90)),
                    ("Fort", Color::srgb(0.40, 0.46, 0.53)),
                    ("Depot", Color::srgb(0.83, 0.88, 1.0)),
                    ("Dead agent", Color::srgb(0.35, 0.35, 0.35)),
                ] {
                    legend
                        .spawn(Node {
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(7.0),
                            ..default()
                        })
                        .with_children(|row| {
                            row.spawn((
                                Node {
                                    width: Val::Px(15.0),
                                    height: Val::Px(15.0),
                                    ..default()
                                },
                                BackgroundColor(color),
                            ));
                            row.spawn((
                                Text::new(label),
                                TextFont {
                                    font_size: FontSize::Px(13.0),
                                    ..default()
                                },
                                TextColor(Color::WHITE),
                            ));
                        });
                }
            });
        });
    commands.insert_resource(view);
}

fn camera_view(which: usize) -> Transform {
    if which == 4 {
        let distance = simulation::WORLD_HALF * 2.0;
        Transform::from_xyz(0.0, distance * 1.25, distance * 1.2).looking_at(Vec3::ZERO, Vec3::Y)
    } else {
        let center = match which {
            1 => Vec3::new(-160.0, 0.0, -120.0),
            2 => Vec3::new(-55.0, 0.0, -55.0),
            _ => Vec3::new(160.0, 0.0, -120.0),
        };
        Transform::from_translation(center + Vec3::new(0.0, 30.0, 48.0)).looking_at(center, Vec3::Y)
    }
}

pub(super) fn camera_shortcuts(
    keys: Res<ButtonInput<KeyCode>>,
    mut camera: Query<(&mut Transform, &mut FreeCameraState), With<FreeCamera>>,
) {
    let preset = [
        (KeyCode::Digit1, 1),
        (KeyCode::Digit2, 2),
        (KeyCode::Digit3, 3),
        (KeyCode::Digit4, 4),
    ]
    .into_iter()
    .find_map(|(key, preset)| keys.just_pressed(key).then_some(preset));
    let Some(preset) = preset else {
        return;
    };
    let Ok((mut transform, mut state)) = camera.single_mut() else {
        return;
    };
    *transform = camera_view(preset);
    let (yaw, pitch, _) = transform.rotation.to_euler(EulerRot::YXZ);
    state.yaw = yaw;
    state.pitch = pitch;
    state.velocity = Vec3::ZERO;
    state.rotation_curve = None;
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)] // Independent ECS accesses.
pub(super) fn snapshot(
    config: Res<Config>,
    speed: Res<SimulationSpeed>,
    view: Res<ViewMesh>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut metrics: ResMut<Metrics>,
    agents: Query<(Entity, &Agent, &Health)>,
    mut removed_agents: RemovedComponents<Agent>,
    mut removed_health: RemovedComponents<Health>,
    mut index: Local<SnapshotIndex>,
    mut nodes: Query<(&NodeVisual, &mut Transform)>,
    resources: Res<Resources>,
) {
    if !removed_agents.is_empty() || !removed_health.is_empty() {
        index.dirty = true;
        removed_agents.clear();
        removed_health.clear();
    }
    if !metrics.frame.is_multiple_of(config.snapshot_every) {
        return;
    }
    let started = Instant::now();
    let count = agents.iter().len();
    if index.count != count || index.dirty {
        let extent = agents
            .iter()
            .map(|(_, agent, _)| agent.id as usize + 1)
            .max()
            .unwrap_or(0)
            .max(index.entities.len());
        index.entities.clear();
        index.entities.resize(extent, Entity::PLACEHOLDER);
        for (entity, agent, _) in &agents {
            if let Some(slot) = index.entities.get_mut(agent.id as usize) {
                *slot = entity;
            }
        }
        index.count = count;
        index.dirty = false;
    }
    let Some(mut buffer) = buffers.get_mut(&view.states) else {
        return;
    };
    let Some(states) = buffer.cast_slice_mut::<[f32; 4]>() else {
        return;
    };
    let chunk_size = index.entities.len().div_ceil(config.workers * 4).max(1024);
    let mut active_states = &mut states[..index.entities.len()];
    let partial =
        active_states.par_chunk_map_mut(ComputeTaskPool::get(), chunk_size, |chunk, states| {
            let mut activities = [0_usize; 16];
            let mut jobs = [[0_usize; simulation::JOB_COUNT]; 2];
            let mut moving = 0;
            let mut fleeing = 0;
            for (offset, state) in states.iter_mut().enumerate() {
                let entity = index.entities[chunk * chunk_size + offset];
                let Ok((_, agent, health)) = agents.get(entity) else {
                    *state = [0.0, -10_000.0, 0.0, simulation::DEAD as f32];
                    continue;
                };
                let health_fraction = health.fraction().clamp(0.0, 1.0);
                if health_fraction == 0.0 && agent.death_age >= 3.0 {
                    activities[usize::from(simulation::DEAD)] += 1;
                    *state = [0.0, -10_000.0, 0.0, simulation::DEAD as f32];
                    continue;
                }
                let stage = if health_fraction == 0.0 {
                    simulation::DEAD
                } else {
                    agent.stage
                };
                activities[usize::from(stage)] += 1;
                if health_fraction > 0.0 {
                    jobs[agent.faction.index()][agent.job as usize] += 1;
                }
                moving += usize::from(speed.0 > 0.0 && agent.moved && health_fraction > 0.0);
                fleeing += usize::from(agent.personal_active && health_fraction > 0.0);
                let health_quantized = (health_fraction * 63.0).round() as u32;
                let flash = u32::from(agent.attack_flash > 0.0);
                let encoded = (health_quantized * 64 + flash * 32 + u32::from(agent.timer % 30))
                    as f32
                    / 4096.0;
                let flags = stage as f32
                    + if agent.carrying { 16.0 } else { 0.0 }
                    + if agent.role == Role::Guard { 32.0 } else { 0.0 }
                    + (agent.job as u32 * 64) as f32
                    + encoded;
                *state = [agent.position.x, agent.position.y, agent.heading, flags];
            }
            (activities, jobs, moving, fleeing)
        });
    let mut activities = [0_usize; 16];
    let mut jobs = [[0_usize; simulation::JOB_COUNT]; 2];
    let mut moving = 0;
    let mut fleeing = 0;
    for (counts, job_counts, count_moving, count_fleeing) in partial {
        for (total, count) in activities.iter_mut().zip(counts) {
            *total += count;
        }
        for (totals, counts) in jobs.iter_mut().zip(job_counts) {
            for (total, count) in totals.iter_mut().zip(counts) {
                *total += count;
            }
        }
        moving += count_moving;
        fleeing += count_fleeing;
    }
    for (node, mut transform) in &mut nodes {
        let fraction = resources.node_fraction(node.0).clamp(0.0, 1.0);
        transform.scale = Vec3::splat(0.15 + 0.85 * fraction.sqrt());
    }
    metrics.activities = activities;
    metrics.jobs = jobs;
    metrics.moving = moving;
    metrics.fleeing = fleeing;
    metrics.population = count;
    metrics.current.snapshot = millis(started);
}

fn write_agent(positions: &mut [[f32; 3]], id: u32) {
    let local = [
        [-0.25, 0.0, -0.18],
        [0.25, 0.0, -0.18],
        [0.0, 0.0, 0.38],
        [0.0, 0.85, 0.0],
    ];
    let start = id as usize * 4;
    for (slot, [x, y, z]) in positions[start..start + 4].iter_mut().zip(local) {
        *slot = [x, y, z];
    }
}

pub(super) fn update_hud(
    metrics: Res<Metrics>,
    simulation: Res<SimulationFrame>,
    config: Res<Config>,
    resources: Res<Resources>,
    coordinators: Res<Coordinators>,
    render_timing: Res<RenderTiming>,
    panel: Res<PanelState>,
    speed: Res<SimulationSpeed>,
    mut next_refresh: Local<Option<Instant>>,
    mut summary: Query<&mut Text, (With<SummaryText>, Without<MetricsText>)>,
    mut detail: Query<&mut Text, (With<MetricsText>, Without<SummaryText>)>,
) {
    let now = Instant::now();
    if next_refresh.is_some_and(|deadline| now < deadline)
        && !panel.is_changed()
        && !speed.is_changed()
    {
        return;
    }
    *next_refresh = Some(now + std::time::Duration::from_millis(250));
    let Ok(mut summary) = summary.single_mut() else {
        return;
    };
    let Ok(mut detail) = detail.single_mut() else {
        return;
    };
    let s = metrics.current;
    let rate = metrics.rate.last.map_or_else(
        || "FPS: measuring | longest: measuring".to_string(),
        |(fps, worst)| format!("FPS {fps:.1} | longest {worst:.2} ms (last second)"),
    );
    let actual_speed = if config.fixed_step {
        "fixed-step".to_string()
    } else {
        metrics
            .actual_speed
            .map_or_else(|| "measuring".to_string(), |value| format!("{value:.1}x"))
    };
    summary.0 = format!(
        "{} / {} agents | {rate} | clock {actual_speed} | sim tick {} | {} steps/frame | {} plans completed | {} moving",
        metrics.population, config.agents, simulation.0, s.sim_steps, s.completed, metrics.moving
    );
    let Some(active) = panel.active else {
        return;
    };
    if active == Panel::Legend {
        return;
    }
    let load =
        |value: &std::sync::atomic::AtomicU64| value.load(std::sync::atomic::Ordering::Relaxed);
    let jobs = |faction: usize| {
        metrics.jobs[faction]
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(" / ")
    };
    let blue = resources.stocks(Faction::Blue);
    let red = resources.stocks(Faction::Red);
    let a = metrics.activities;
    let blue_workers: usize = metrics.jobs[0][..7].iter().sum();
    let blue_soldiers: usize = metrics.jobs[0][7..].iter().sum();
    let red_workers: usize = metrics.jobs[1][..7].iter().sum();
    let red_soldiers: usize = metrics.jobs[1][7..].iter().sum();
    detail.0 = match active {
        Panel::Factions => {
            let diplomacy = if coordinators.0[0].hostile {
                "BLUE HAS DISCOVERED RED".to_string()
            } else {
                "BLUE HAS NOT DISCOVERED RED".to_string()
            };
            format!(
                "{diplomacy} | priorities: blue {} / red {}\nBLUE: {blue_workers} workers, {blue_soldiers} soldiers | RED: {red_workers} workers, {red_soldiers} soldiers\nRecruited: blue {} / red {}\nJobs: wood / food / stone / haul / refine / build / plant / guard / recon / raid\nBLUE {}\nRED  {}\nGathering {} | carrying {} | planting {} | building {} | fleeing {}\n[1] blue depot  [2] resource  [3] red depot  [4] overview\nWASD fly, Space/Ctrl camera up/down, right mouse look, Shift fast",
                coordinators.0[0].priority_name(),
                coordinators.0[1].priority_name(),
                load(&resources.births[0]),
                load(&resources.births[1]),
                jobs(0),
                jobs(1),
                a[simulation::WORKER_GATHER as usize],
                a[simulation::WORKER_RETURN as usize],
                a[simulation::WORKER_PLANT as usize] + a[simulation::WORKER_PLANT_TRAVEL as usize],
                a[simulation::WORKER_BUILD as usize] + a[simulation::WORKER_BUILD_TRAVEL as usize],
                metrics.fleeing
            )
        }
        Panel::Economy => {
            let counts = |faction: Faction, kind| {
                faction
                    .depot_indices()
                    .into_iter()
                    .map(|i| resources.building_level(i, kind))
                    .sum::<u32>()
            };
            format!(
                "Stock: wood / food / stone / lumber / rations / bricks / metal ore\nFACTION 1: {} / {} / {} / {} / {} / {} / {}\nFACTION 2: {} / {} / {} / {} / {} / {} / {}\nHomes / barracks / refineries / forts: faction 1 {} / {} / {} / {} | faction 2 {} / {} / {} / {}\nPlanted {} | built {} | refined {} | repaired {} | shipped {} | missed meals {} | node stock {}",
                blue[0],
                blue[1],
                blue[2],
                blue[3],
                blue[4],
                blue[5],
                blue[6],
                red[0],
                red[1],
                red[2],
                red[3],
                red[4],
                red[5],
                red[6],
                counts(Faction::Blue, simulation::HOME),
                counts(Faction::Blue, simulation::BARRACKS),
                counts(Faction::Blue, simulation::REFINERY),
                counts(Faction::Blue, simulation::FORT),
                counts(Faction::Red, simulation::HOME),
                counts(Faction::Red, simulation::BARRACKS),
                counts(Faction::Red, simulation::REFINERY),
                counts(Faction::Red, simulation::FORT),
                load(&resources.planted),
                load(&resources.built),
                load(&resources.refined),
                load(&resources.repaired),
                load(&resources.shipped_resources),
                load(&resources.hungry),
                resources.remaining()
            )
        }
        Panel::Military => {
            let durability = |faction: Faction| {
                faction
                    .depot_indices()
                    .into_iter()
                    .map(|i| resources.durability(i))
                    .sum::<u32>()
            };
            format!(
                "Investigating {} | chasing {} | raids outbound {} | returning {}\nDead {} | hits {} | deaths {} | respawns {} | blocked spawn attempts {}\nKills faction 1 {} / faction 2 {} | loot delivered {} / {}\nRecon reports {} / {} | depot health {}/2000 / {}/2000\nGuards defend their depots and respond to nearby raid alerts.",
                a[simulation::GUARD_INVESTIGATE as usize],
                a[simulation::GUARD_CHASE as usize],
                a[simulation::GUARD_RAID as usize],
                a[simulation::GUARD_RAID_RETURN as usize],
                a[simulation::DEAD as usize],
                load(&resources.hits),
                load(&resources.deaths),
                load(&resources.respawns),
                load(&resources.spawn_blocked),
                load(&resources.faction_kills[0]),
                load(&resources.faction_kills[1]),
                load(&resources.plundered[0]),
                load(&resources.plundered[1]),
                load(&resources.recon_reports[0]),
                load(&resources.recon_reports[1]),
                durability(Faction::Blue),
                durability(Faction::Red)
            )
        }
        Panel::Timing => {
            let rows = if let Some(rows) = &metrics.stages.last {
                [
                    rows[0].line("Plan activation ", "queued"),
                    rows[1].line("Spatial index    ", "visited; living indexed"),
                    rows[2].line("Faction AI       ", "coordinators"),
                    rows[3].line("Awareness        ", "agents visited; staggered"),
                    rows[4].line("Worker decisions ", "visited; staggered"),
                    rows[5].line("Guard decisions  ", "visited; staggered"),
                    rows[6].line("Navigation       ", "visited; avoidance staggered"),
                    rows[7].line("Behavior actions ", "visited"),
                    rows[8].line("Plan transitions ", "completed"),
                    rows[9].line("Plan restart     ", "restarted"),
                    rows[10].line("Visual snapshot  ", "represented"),
                ]
                .join("\n")
            } else {
                "Stage timings: measuring first second...".into()
            };
            let render_row = {
                let state = render_timing
                    .state
                    .lock()
                    .unwrap_or_else(|error| error.into_inner());
                state.last.map_or_else(
                    || "Render CPU: measuring...".to_string(),
                    |row| row.line("Render CPU       ", "agents represented in one batch"),
                )
            };
            format!(
                "PER SECOND: min / average / max wall ms | entities corresponding to min / avg / max\n{rows}\n{render_row}\nWorker decisions can overlap guard sensing and decisions. GPU time is not measured."
            )
        }
        Panel::Legend => unreachable!(),
    };
}

pub(super) fn capture(config: Res<Config>, metrics: Res<Metrics>, mut commands: Commands) {
    if metrics.frame == config.capture_frame {
        if let Some(path) = &config.capture {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_buttons_set_virtual_time_and_slider_value() {
        let mut app = App::new();
        app.init_resource::<SimulationSpeed>()
            .init_resource::<Time<Virtual>>()
            .add_systems(Update, speed_controls);
        let slider = app.world_mut().spawn((SpeedSlider, SliderValue(1.0))).id();
        let button = app
            .world_mut()
            .spawn((Button, SpeedButton(10.0), Pressed))
            .id();
        app.update();
        assert_eq!(app.world().resource::<SimulationSpeed>().0, 10.0);
        assert_eq!(
            app.world().resource::<Time<Virtual>>().relative_speed(),
            10.0
        );
        assert_eq!(app.world().get::<SliderValue>(slider).unwrap().0, 10.0);
        app.world_mut().entity_mut(button).remove::<Pressed>();
        app.world_mut().spawn((Button, SpeedButton(0.0), Pressed));
        app.update();
        assert_eq!(app.world().resource::<SimulationSpeed>().0, 0.0);
        assert_eq!(
            app.world().resource::<Time<Virtual>>().relative_speed(),
            0.0
        );
        assert_eq!(app.world().get::<SliderValue>(slider).unwrap().0, 0.0);
    }

    #[test]
    fn faction_panels_choose_jobs_and_settlements_independently() {
        let mut app = App::new();
        app.insert_resource(PanelState {
            active: Some(Panel::Factions),
        })
        .init_resource::<FactionViews>()
        .add_systems(Update, faction_panel_controls);
        let board = app
            .world_mut()
            .spawn((
                FactionBoard,
                Node {
                    display: Display::None,
                    ..default()
                },
            ))
            .id();
        let faction_one = app
            .world_mut()
            .spawn((
                FactionViewBody(0, FactionView::Settlements),
                Node::default(),
            ))
            .id();
        let faction_two = app
            .world_mut()
            .spawn((FactionViewBody(1, FactionView::Jobs), Node::default()))
            .id();
        app.world_mut().spawn((
            Button,
            FactionViewButton(0, FactionView::Settlements),
            Pressed,
        ));
        app.update();
        assert_eq!(
            app.world().get::<Node>(board).unwrap().display,
            Display::Flex
        );
        assert_eq!(
            app.world().get::<Node>(faction_one).unwrap().display,
            Display::Flex
        );
        assert_eq!(
            app.world().get::<Node>(faction_two).unwrap().display,
            Display::Flex
        );
    }

    #[test]
    fn setup_menu_changes_settings_and_starts_only_when_requested() {
        let mut app = App::new();
        app.insert_resource(Config {
            agents: 500_000,
            initial_agents: 2_000,
            resource_nodes: 64,
            faction_colors: [[0.08, 0.65, 1.0, 1.0], [1.0, 0.25, 0.20, 1.0]],
            frames: 0,
            warmup: 0,
            snapshot_every: 1,
            workers: 2,
            speed: simulation::SPEED,
            sim_speed: 1.0,
            view: 1,
            capture: None,
            capture_frame: 0,
            headless: false,
            fixed_step: false,
        })
        .insert_resource(Launch(LaunchPhase::Menu))
        .add_systems(Update, menu_controls);
        let button = app
            .world_mut()
            .spawn((
                Button,
                MenuChoice::Resources,
                BackgroundColor(Color::BLACK),
                Pressed,
            ))
            .id();
        app.update();
        assert_eq!(app.world().resource::<Config>().resource_nodes, 16);
        assert!(app.world().resource::<Launch>().0 == LaunchPhase::Menu);
        app.world_mut().entity_mut(button).remove::<Pressed>();
        app.world_mut().spawn((
            Button,
            MenuChoice::Start,
            BackgroundColor(Color::BLACK),
            Pressed,
        ));
        app.update();
        assert!(app.world().resource::<Launch>().0 == LaunchPhase::Starting);
    }

    #[test]
    fn panel_buttons_select_and_hide_details() {
        let mut app = App::new();
        app.init_resource::<PanelState>()
            .add_systems(Update, panel_controls);
        let detail = app
            .world_mut()
            .spawn((
                Node {
                    display: Display::None,
                    ..default()
                },
                MetricsText,
            ))
            .id();
        let legend = app
            .world_mut()
            .spawn((
                Node {
                    display: Display::None,
                    ..default()
                },
                LegendPanel,
            ))
            .id();
        let button = app
            .world_mut()
            .spawn((
                Button,
                Hovered::default(),
                PanelButton(Some(Panel::Economy)),
                BackgroundColor(Color::BLACK),
                Pressed,
            ))
            .id();
        app.update();
        assert_eq!(
            app.world().resource::<PanelState>().active,
            Some(Panel::Economy)
        );
        assert_eq!(
            app.world().get::<Node>(detail).unwrap().display,
            Display::Flex
        );
        assert_eq!(
            app.world().get::<Node>(legend).unwrap().display,
            Display::None
        );
        app.world_mut().entity_mut(button).remove::<Pressed>();
        let legend_button = app
            .world_mut()
            .spawn((
                Button,
                Hovered::default(),
                PanelButton(Some(Panel::Legend)),
                BackgroundColor(Color::BLACK),
                Pressed,
            ))
            .id();
        app.update();
        assert_eq!(
            app.world().resource::<PanelState>().active,
            Some(Panel::Legend)
        );
        assert_eq!(
            app.world().get::<Node>(detail).unwrap().display,
            Display::None
        );
        assert_eq!(
            app.world().get::<Node>(legend).unwrap().display,
            Display::Flex
        );
        app.world_mut()
            .entity_mut(legend_button)
            .remove::<Pressed>();
        app.world_mut().spawn((
            Button,
            Hovered::default(),
            PanelButton(None),
            BackgroundColor(Color::BLACK),
            Pressed,
        ));
        app.update();
        assert_eq!(app.world().resource::<PanelState>().active, None);
        assert_eq!(
            app.world().get::<Node>(detail).unwrap().display,
            Display::None
        );
    }

    #[test]
    fn snapshot_tracks_replacement_after_a_skipped_refresh() {
        ComputeTaskPool::get_or_init(bevy_tasks::TaskPool::new);
        let mut app = App::new();
        app.insert_resource(Config {
            agents: 2,
            initial_agents: 2,
            resource_nodes: 64,
            faction_colors: [[0.08, 0.65, 1.0, 1.0], [1.0, 0.25, 0.20, 1.0]],
            frames: 0,
            warmup: 0,
            snapshot_every: 2,
            workers: 2,
            speed: simulation::SPEED,
            sim_speed: 1.0,
            view: 1,
            capture: None,
            capture_frame: 0,
            headless: true,
            fixed_step: false,
        })
        .init_resource::<Metrics>()
        .init_resource::<SimulationSpeed>()
        .init_resource::<Resources>()
        .init_resource::<Assets<ShaderBuffer>>()
        .add_systems(Update, snapshot);
        let buffer = app
            .world_mut()
            .resource_mut::<Assets<ShaderBuffer>>()
            .add(ShaderBuffer::new(
                vec![[0.0_f32; 4]; 2],
                RenderAssetUsages::MAIN_WORLD,
            ));
        app.insert_resource(ViewMesh {
            states: buffer.clone(),
        });
        let mut first = Agent::new(0, Role::Worker);
        first.position = Vec2::new(11.0, 12.0);
        let old = app
            .world_mut()
            .spawn((first, Health::new(Role::Worker)))
            .id();
        let mut second = Agent::new(1, Role::Worker);
        second.position = Vec2::new(21.0, 22.0);
        app.world_mut().spawn((second, Health::new(Role::Worker)));

        app.world_mut().resource_mut::<Metrics>().frame = 1;
        app.update();
        app.world_mut().resource_mut::<Metrics>().frame = 2;
        app.update();
        let states = app
            .world()
            .resource::<Assets<ShaderBuffer>>()
            .get(&buffer)
            .unwrap()
            .cast_slice::<[f32; 4]>()
            .unwrap();
        assert_eq!(&states[0][..2], &[11.0, 12.0]);
        assert_eq!(&states[1][..2], &[21.0, 22.0]);

        app.world_mut().despawn(old);
        let mut replacement = Agent::new(0, Role::Worker);
        replacement.position = Vec2::new(31.0, 32.0);
        replacement.role = Role::Guard;
        replacement.job = simulation::Job::Guard;
        replacement.stage = simulation::GUARD_PATROL;
        replacement.carrying = true;
        app.world_mut()
            .spawn((replacement, Health::new(Role::Worker)));
        app.world_mut().resource_mut::<Metrics>().frame = 3;
        app.update();
        app.world_mut().resource_mut::<Metrics>().frame = 4;
        app.update();
        let states = app
            .world()
            .resource::<Assets<ShaderBuffer>>()
            .get(&buffer)
            .unwrap()
            .cast_slice::<[f32; 4]>()
            .unwrap();
        assert_eq!(&states[0][..2], &[31.0, 32.0]);
        assert_eq!(&states[1][..2], &[21.0, 22.0]);
        assert_eq!((states[0][3] as u32 / 32) % 2, 1);
        assert_eq!((states[0][3] as u32 / 16) % 2, 1);
        assert_eq!((states[1][3] as u32 / 32) % 2, 0);
        assert_eq!(
            app.world()
                .resource::<Metrics>()
                .activities
                .iter()
                .sum::<usize>(),
            2
        );
    }
}
