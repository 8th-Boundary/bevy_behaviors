#![allow(dead_code)]

use bevy::{
    camera_controller::free_camera::FreeCamera,
    material::OpaqueRendererMethod,
    mesh::MeshTag,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    reflect::TypePath,
    render::{
        render_resource::{AsBindGroup, BufferUsages},
        storage::ShaderBuffer,
    },
    shader::ShaderRef,
};
use bevy_behaviors::prelude::*;
use smallvec::SmallVec;

use super::behaviors::{Rotate, Scale, Tint, Translate};
use super::config::BenchConfig;
use super::stats::BenchStats;
use super::util::SplitMix64;

pub(crate) const VISUAL_ENTITY_COUNT: usize = 10_000;
const INSTANCE_COLOR_SHADER: &str = "embedded://stress/shaders/instance_color.wgsl";

#[derive(Component)]
pub(crate) struct DemoCube;

#[derive(Resource, Clone, Copy, Debug)]
pub(crate) struct VisualLayout {
    base_count: usize,
    columns: usize,
    spacing: f32,
    origin_x: f32,
    origin_z: f32,
    height: f32,
}

impl VisualLayout {
    fn position_for(self, entity_index: usize) -> Vec3 {
        let row = entity_index / self.columns;
        let col = entity_index % self.columns;
        Vec3::new(
            self.origin_x + col as f32 * self.spacing,
            self.height,
            self.origin_z + row as f32 * self.spacing,
        )
    }
}

#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct VisualGeneration(pub u64);

#[derive(Resource, Clone, Debug)]
pub(crate) struct VisualSpawnAssets {
    cube_mesh: Handle<Mesh>,
    visual_material: Handle<VisualMaterial>,
}

#[derive(Resource, Debug)]
pub(crate) struct VisualPopulation {
    pub(crate) entities: Vec<Entity>,
}

impl Default for VisualPopulation {
    fn default() -> Self {
        Self {
            entities: Vec::with_capacity(VISUAL_ENTITY_COUNT),
        }
    }
}

impl VisualPopulation {
    pub(crate) fn with_capacity(capacity: usize) -> Self {
        Self {
            entities: Vec::with_capacity(capacity),
        }
    }

    #[inline]
    pub(crate) fn len(&self) -> usize {
        self.entities.len()
    }
}

#[derive(Resource, Debug)]
pub(crate) struct InstanceColorBuffer {
    pub(crate) handle: Handle<ShaderBuffer>,
    pub(crate) len: usize,
    pub(crate) capacity: usize,
}

impl InstanceColorBuffer {
    pub(crate) fn new(handle: Handle<ShaderBuffer>, len: usize, capacity: usize) -> Self {
        Self {
            handle,
            len,
            capacity,
        }
    }
}

#[derive(Resource, Clone, Copy, Debug, Default)]
pub(crate) struct VisualSpawnSequence(pub u64);

#[derive(Clone, Copy, Debug)]
struct VisualPhaseState {
    translation: Vec3,
    rotation: Quat,
    scale: Vec3,
    tint: Color,
}

impl VisualPhaseState {
    #[inline]
    fn new(translation: Vec3, rotation: Quat, scale: Vec3, tint: Color) -> Self {
        Self {
            translation,
            rotation,
            scale,
            tint,
        }
    }
}

pub(crate) type VisualMaterial = ExtendedMaterial<StandardMaterial, InstanceColorExtension>;

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone, Default)]
pub(crate) struct InstanceColorExtension {
    #[storage(100, read_only)]
    colors: Handle<ShaderBuffer>,
}

impl MaterialExtension for InstanceColorExtension {
    fn fragment_shader() -> ShaderRef {
        INSTANCE_COLOR_SHADER.into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

#[derive(Component)]
pub(crate) struct BenchEntity;

#[derive(Component, Clone, Debug)]
pub(crate) struct BenchPosition(pub Vec3);

#[derive(Component, Clone, Debug)]
pub(crate) struct BenchRotation(pub Quat);

#[derive(Component, Clone, Debug)]
pub(crate) struct BenchScale(pub Vec3);

#[derive(Component, Clone, Debug)]
pub(crate) struct BenchColor(pub Color);

#[derive(Clone, Copy)]
enum VisualKind {
    Translate,
    Rotate,
    Scale,
    Tint,
}

#[derive(Clone)]
enum VisualEntry {
    Translate(Translate),
    Rotate(Rotate),
    Scale(Scale),
    Tint(Tint),
}

#[derive(Clone, Copy)]
enum BenchKind {
    Translate,
    Rotate,
    Scale,
    Tint,
}

#[derive(Clone)]
enum BenchEntry {
    Translate(Translate),
    Rotate(Rotate),
    Scale(Scale),
    Tint(Tint),
}

type VisualBundle = (
    Name,
    DemoCube,
    MeshTag,
    Mesh3d,
    MeshMaterial3d<VisualMaterial>,
    Transform,
    VisualGeneration,
    Translate,
    Rotate,
    Scale,
    Tint,
    Plan,
);

type BenchBundle = (
    BenchEntity,
    BenchPosition,
    BenchRotation,
    BenchScale,
    BenchColor,
    Plan,
);

type PreloadedBenchBundle = (
    BenchEntity,
    BenchPosition,
    BenchRotation,
    BenchScale,
    BenchColor,
    Translate,
    Rotate,
    Scale,
    Tint,
    Plan,
);

struct PreparedVisualScene {
    layout: VisualLayout,
    color_buffer: InstanceColorBuffer,
    spawn_assets: VisualSpawnAssets,
    bundles: Vec<VisualBundle>,
}

pub(crate) struct PreparedBenchSetup {
    pub(crate) bundles: Vec<BenchBundle>,
}

pub(crate) struct PreparedPreloadedBenchSetup {
    pub(crate) bundles: Vec<PreloadedBenchBundle>,
}

pub(crate) fn setup_scene(
    mut commands: Commands,
    config: Res<BenchConfig>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut visual_materials: ResMut<Assets<VisualMaterial>>,
    mut color_buffers: ResMut<Assets<ShaderBuffer>>,
) {
    if let Err(error) = setup_scene_impl(
        &mut commands,
        config.entities,
        &mut meshes,
        &mut materials,
        &mut visual_materials,
        &mut color_buffers,
    ) {
        panic!("failed to seed behaviors demo: {error}");
    }
}

fn setup_scene_impl(
    commands: &mut Commands,
    entity_count: usize,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    visual_materials: &mut Assets<VisualMaterial>,
    color_buffers: &mut Assets<ShaderBuffer>,
) -> Result<(), BehaviorError> {
    let PreparedVisualScene {
        layout,
        color_buffer,
        spawn_assets,
        bundles,
    } = prepare_visual_scene(entity_count, meshes, visual_materials, color_buffers)?;

    commands.insert_resource(ClearColor(Color::srgb(0.53, 0.79, 0.96)));
    commands.insert_resource(layout);
    commands.insert_resource(color_buffer);
    commands.insert_resource(spawn_assets);
    commands.insert_resource(VisualPopulation::with_capacity(entity_count));
    commands.insert_resource(VisualSpawnSequence::default());

    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 120.0, 145.0).looking_at(Vec3::ZERO, Vec3::Y),
        FreeCamera {
            sensitivity: 0.18,
            key_forward: KeyCode::KeyW,
            key_back: KeyCode::KeyS,
            key_left: KeyCode::KeyA,
            key_right: KeyCode::KeyD,
            key_up: KeyCode::Space,
            key_down: KeyCode::ControlLeft,
            key_run: KeyCode::ShiftLeft,
            mouse_key_cursor_grab: MouseButton::Right,
            keyboard_key_toggle_cursor_grab: KeyCode::KeyM,
            walk_speed: 50.0,
            run_speed: 150.0,
            scroll_factor: 0.1,
            friction: 25.0,
            ..default()
        },
    ));

    commands.spawn((
        DirectionalLight {
            illuminance: 16_000.0,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(-90.0, 110.0, 35.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    let terrain_size = (layout.columns as f32 * layout.spacing * 5.0).max(360.0);
    let plane_mesh = meshes.add(Plane3d::new(Vec3::Y, Vec2::splat(terrain_size)));
    let plane_material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.12, 0.46, 0.16),
        perceptual_roughness: 1.0,
        metallic: 0.0,
        ..default()
    });

    commands.spawn((Mesh3d(plane_mesh), MeshMaterial3d(plane_material)));
    commands.spawn_batch(bundles);

    println!("spawned {} visual entities", entity_count);
    Ok(())
}

fn prepare_visual_scene(
    entity_count: usize,
    meshes: &mut Assets<Mesh>,
    visual_materials: &mut Assets<VisualMaterial>,
    color_buffers: &mut Assets<ShaderBuffer>,
) -> Result<PreparedVisualScene, BehaviorError> {
    let cube_mesh = meshes.add(Cuboid::new(0.78, 0.78, 0.78));
    let (columns, rows) = grid_dimensions(entity_count);
    let spacing = 1.30;
    let origin_x = -((columns as f32 - 1.0) * spacing) * 0.5;
    let origin_z = -((rows as f32 - 1.0) * spacing) * 0.5;
    let layout = VisualLayout {
        base_count: entity_count,
        columns,
        spacing,
        origin_x,
        origin_z,
        height: 0.39,
    };

    let mut bundles = Vec::with_capacity(entity_count);
    let mut colors = vec![[0.0, 0.0, 0.0, 1.0]; entity_count];
    let mut color_buffer = ShaderBuffer::from(vec![[0.0, 0.0, 0.0, 1.0]; entity_count]);
    color_buffer.buffer_description.usage |= BufferUsages::COPY_DST;
    let color_buffer_handle = color_buffers.add(color_buffer);
    let visual_material = visual_materials.add(ExtendedMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.28,
            metallic: 0.02,
            reflectance: 0.02,
            opaque_render_method: OpaqueRendererMethod::Forward,
            ..default()
        },
        extension: InstanceColorExtension {
            colors: color_buffer_handle.clone(),
        },
    });
    let spawn_assets = VisualSpawnAssets {
        cube_mesh: cube_mesh.clone(),
        visual_material: visual_material.clone(),
    };

    for (entity_index, color) in colors.iter_mut().enumerate() {
        let base_color = visual_base_color(entity_index, layout);
        *color = color_to_array(base_color);
        bundles.push(build_visual_bundle(
            entity_index,
            layout,
            &spawn_assets,
            0,
            0,
        )?);
    }

    if let Some(mut buffer) = color_buffers.get_mut(&color_buffer_handle) {
        buffer.set_data(colors);
    }

    Ok(PreparedVisualScene {
        layout,
        color_buffer: InstanceColorBuffer::new(color_buffer_handle, entity_count, entity_count),
        spawn_assets,
        bundles,
    })
}

#[allow(dead_code)]
pub(crate) fn setup_bench(mut commands: Commands, config: Res<BenchConfig>) {
    if let Err(error) = setup_bench_impl(&mut commands, &config, true) {
        panic!("failed to seed behaviors stress bench: {error}");
    }
}

#[allow(dead_code)]
pub(crate) fn setup_bench_world(world: &mut World) {
    let config = *world.resource::<BenchConfig>();
    let PreparedBenchSetup { bundles } = match prepare_bench_setup(&config) {
        Ok(setup) => setup,
        Err(error) => panic!("failed to seed behaviors stress bench: {error}"),
    };

    world.spawn_batch(bundles);
    println!("spawned {} benchmark entities", config.entities);
}

#[allow(dead_code)]
pub(crate) fn setup_bench_preloaded(mut commands: Commands, config: Res<BenchConfig>) {
    if let Err(error) = setup_bench_preloaded_impl(&mut commands, &config, true) {
        panic!("failed to seed behaviors stress bench: {error}");
    }
}

#[allow(dead_code)]
pub(crate) fn setup_bench_world_preloaded(world: &mut World) {
    let config = *world.resource::<BenchConfig>();
    let PreparedPreloadedBenchSetup { bundles } = match prepare_preloaded_bench_setup(&config) {
        Ok(setup) => setup,
        Err(error) => panic!("failed to seed preloaded behaviors stress bench: {error}"),
    };

    world.spawn_batch(bundles);
    println!("spawned {} preloaded benchmark entities", config.entities);
}

fn setup_bench_impl(
    commands: &mut Commands,
    config: &BenchConfig,
    log: bool,
) -> Result<(), BehaviorError> {
    let PreparedBenchSetup { bundles } = prepare_bench_setup(config)?;
    commands.spawn_batch(bundles);

    if log {
        println!("spawned {} benchmark entities", config.entities);
    }

    Ok(())
}

fn setup_bench_preloaded_impl(
    commands: &mut Commands,
    config: &BenchConfig,
    log: bool,
) -> Result<(), BehaviorError> {
    let PreparedPreloadedBenchSetup { bundles } = prepare_preloaded_bench_setup(config)?;
    commands.spawn_batch(bundles);

    if log {
        println!("spawned {} preloaded benchmark entities", config.entities);
    }

    Ok(())
}

pub(crate) fn prepare_bench_setup(
    config: &BenchConfig,
) -> Result<PreparedBenchSetup, BehaviorError> {
    let mut bundles = Vec::with_capacity(config.entities);

    for entity_index in 0..config.entities {
        let plan = build_bench_plan(entity_index, config)?;
        bundles.push((
            BenchEntity,
            BenchPosition(Vec3::ZERO),
            BenchRotation(Quat::IDENTITY),
            BenchScale(Vec3::splat(1.0)),
            BenchColor(Color::WHITE),
            plan,
        ));
    }

    Ok(PreparedBenchSetup { bundles })
}

pub(crate) fn prepare_preloaded_bench_setup(
    config: &BenchConfig,
) -> Result<PreparedPreloadedBenchSetup, BehaviorError> {
    let mut bundles = Vec::with_capacity(config.entities);

    for entity_index in 0..config.entities {
        let plan = build_bench_plan(entity_index, config)?;
        let position = BenchPosition(Vec3::ZERO);
        let rotation = BenchRotation(Quat::IDENTITY);
        let scale = BenchScale(Vec3::splat(1.0));
        let color = BenchColor(Color::WHITE);

        bundles.push((
            BenchEntity,
            position,
            rotation,
            scale,
            color,
            inactive_translate(Vec3::ZERO),
            inactive_rotate(),
            inactive_scale(),
            inactive_tint(Color::WHITE),
            plan,
        ));
    }

    Ok(PreparedPreloadedBenchSetup { bundles })
}

fn build_visual_plan(
    entity_index: usize,
    mut state: VisualPhaseState,
    base_color: Color,
    generation: u64,
) -> Result<Plan, BehaviorError> {
    let mut rng = SplitMix64::new(seed_for(entity_index, 0, generation));
    let phase_count = 4 + rng.next_usize(3);
    let mut builder = PlanBuilder::new()
        .with_phase_capacity(phase_count)
        .with_behavior_capacity(phase_count * 4)
        .with_data_capacity(phase_count * 256);
    let mut phase_entries = SmallVec::<[VisualEntry; 4]>::new();

    for phase_index in 0..phase_count {
        fill_visual_phase_entries(
            &mut phase_entries,
            entity_index,
            phase_index,
            &mut state,
            base_color,
            generation,
        );

        builder.begin_phase()?;
        for entry in phase_entries.drain(..) {
            match entry {
                VisualEntry::Translate(value) => {
                    builder.push_behavior(&value)?;
                }
                VisualEntry::Rotate(value) => {
                    builder.push_behavior(&value)?;
                }
                VisualEntry::Scale(value) => {
                    builder.push_behavior(&value)?;
                }
                VisualEntry::Tint(value) => {
                    builder.push_behavior(&value)?;
                }
            }
        }
        builder.end_phase()?;
    }

    builder.build()
}

fn build_bench_plan(entity_index: usize, config: &BenchConfig) -> Result<Plan, BehaviorError> {
    let mut builder = PlanBuilder::new()
        .with_phase_capacity(config.phases)
        .with_behavior_capacity(config.phases * 4)
        .with_data_capacity(config.phases * 128);
    let mut phase_entries = SmallVec::<[BenchEntry; 4]>::new();

    for phase_index in 0..config.phases {
        fill_bench_phase_entries(&mut phase_entries, entity_index, phase_index, config);

        builder.begin_phase()?;
        for entry in phase_entries.drain(..) {
            match entry {
                BenchEntry::Translate(value) => {
                    builder.push_behavior(&value)?;
                }
                BenchEntry::Rotate(value) => {
                    builder.push_behavior(&value)?;
                }
                BenchEntry::Scale(value) => {
                    builder.push_behavior(&value)?;
                }
                BenchEntry::Tint(value) => {
                    builder.push_behavior(&value)?;
                }
            }
        }
        builder.end_phase()?;
    }

    builder.build()
}

fn fill_visual_phase_entries(
    entries: &mut SmallVec<[VisualEntry; 4]>,
    entity_index: usize,
    phase_index: usize,
    state: &mut VisualPhaseState,
    base_color: Color,
    generation: u64,
) {
    entries.clear();

    let mut rng = SplitMix64::new(seed_for(entity_index, phase_index, generation));
    let mut kinds = [
        VisualKind::Translate,
        VisualKind::Rotate,
        VisualKind::Scale,
        VisualKind::Tint,
    ];
    rng.shuffle(&mut kinds);

    let phase_origin = state.translation;
    let movement_target = random_visual_target(entity_index, phase_index, phase_origin, &mut rng);
    let count = 1 + rng.next_usize(kinds.len());

    for (slot, kind) in kinds.into_iter().take(count).enumerate() {
        entries.push(match kind {
            VisualKind::Translate => {
                let (entry, next) = make_visual_translate(
                    entity_index,
                    phase_index,
                    slot,
                    state.translation,
                    movement_target,
                    &mut rng,
                );
                state.translation = next;
                VisualEntry::Translate(entry)
            }
            VisualKind::Rotate => {
                let (entry, next) = make_visual_rotate(
                    entity_index,
                    phase_index,
                    slot,
                    phase_origin,
                    movement_target,
                    state.rotation,
                    &mut rng,
                );
                state.rotation = next;
                VisualEntry::Rotate(entry)
            }
            VisualKind::Scale => {
                let (entry, next) =
                    make_visual_scale(entity_index, phase_index, slot, state.scale, &mut rng);
                state.scale = next;
                VisualEntry::Scale(entry)
            }
            VisualKind::Tint => {
                let (entry, next) = make_visual_tint(
                    entity_index,
                    phase_index,
                    slot,
                    state.tint,
                    base_color,
                    &mut rng,
                );
                state.tint = next;
                VisualEntry::Tint(entry)
            }
        });
    }
}

fn fill_bench_phase_entries(
    entries: &mut SmallVec<[BenchEntry; 4]>,
    entity_index: usize,
    phase_index: usize,
    config: &BenchConfig,
) {
    entries.clear();

    let mut rng = SplitMix64::new(seed_for(entity_index, phase_index, 0));
    let mut kinds = [
        BenchKind::Translate,
        BenchKind::Rotate,
        BenchKind::Scale,
        BenchKind::Tint,
    ];
    rng.shuffle(&mut kinds);

    let span = config.max_behaviors.saturating_sub(config.min_behaviors);
    let count = if span == 0 {
        config.min_behaviors
    } else {
        config.min_behaviors + rng.next_usize(span + 1)
    }
    .min(kinds.len());

    for (slot, kind) in kinds.into_iter().take(count).enumerate() {
        entries.push(match kind {
            BenchKind::Translate => BenchEntry::Translate(make_bench_translate(
                entity_index,
                phase_index,
                slot,
                &mut rng,
            )),
            BenchKind::Rotate => {
                BenchEntry::Rotate(make_bench_rotate(entity_index, phase_index, slot, &mut rng))
            }
            BenchKind::Scale => {
                BenchEntry::Scale(make_bench_scale(entity_index, phase_index, slot, &mut rng))
            }
            BenchKind::Tint => {
                BenchEntry::Tint(make_bench_tint(entity_index, phase_index, slot, &mut rng))
            }
        });
    }
}

fn inactive_translate(start: Vec3) -> Translate {
    Translate::new(start, start, 0.0)
}

fn inactive_rotate() -> Rotate {
    Rotate::new(Quat::IDENTITY, Quat::IDENTITY, 0.0)
}

fn inactive_scale() -> Scale {
    Scale::new(Vec3::splat(1.0), Vec3::splat(1.0), 0.0)
}

fn inactive_tint(start: Color) -> Tint {
    Tint::new(start, start, 0.0)
}

fn make_visual_translate(
    entity_index: usize,
    phase_index: usize,
    slot: usize,
    start: Vec3,
    end: Vec3,
    rng: &mut SplitMix64,
) -> (Translate, Vec3) {
    let speed = rng.next_f32(0.95, 2.15)
        + (entity_index % 5) as f32 * 0.03
        + phase_index as f32 * 0.04
        + slot as f32 * 0.02;
    (Translate::new(start, end, speed), end)
}

fn make_visual_rotate(
    entity_index: usize,
    phase_index: usize,
    slot: usize,
    origin: Vec3,
    target: Vec3,
    start: Quat,
    rng: &mut SplitMix64,
) -> (Rotate, Quat) {
    let end = rotation_towards_point(origin, target, start)
        * Quat::from_rotation_x(rng.next_f32(-14.0, 14.0).to_radians())
        * Quat::from_rotation_z(rng.next_f32(-14.0, 14.0).to_radians());
    let speed = rng.next_f32(8.0, 22.0)
        + (entity_index % 9) as f32 * 0.25
        + phase_index as f32 * 0.20
        + slot as f32 * 0.15;
    (Rotate::new(start, end, speed), end)
}

fn make_visual_scale(
    _entity_index: usize,
    _phase_index: usize,
    _slot: usize,
    start: Vec3,
    rng: &mut SplitMix64,
) -> (Scale, Vec3) {
    let x_factor = 1.0 + signed_offset(rng, 0.10, 0.22);
    let y_factor = 1.0 + signed_offset(rng, 0.10, 0.22);
    let z_factor = 1.0 + signed_offset(rng, 0.10, 0.22);
    let target = Vec3::new(
        (start.x * x_factor).clamp(0.45, 1.85),
        (start.y * y_factor).clamp(0.45, 1.85),
        (start.z * z_factor).clamp(0.45, 1.85),
    );
    (
        Scale::new(start, target, rng.next_f32(0.035, 0.085)),
        target,
    )
}

fn make_visual_tint(
    entity_index: usize,
    phase_index: usize,
    slot: usize,
    start: Color,
    base_color: Color,
    rng: &mut SplitMix64,
) -> (Tint, Color) {
    let base = base_color.to_srgba();
    let random = Color::srgba(
        rng.next_f32(0.08, 1.00),
        rng.next_f32(0.08, 1.00),
        rng.next_f32(0.08, 1.00),
        1.0,
    )
    .to_srgba();
    let random_mix = rng.next_f32(0.55, 0.92);
    let base_mix = 1.0 - random_mix;
    let end = Color::srgba(
        (base.red * base_mix
            + random.red * random_mix
            + rng.next_f32(-0.06, 0.06)
            + (entity_index % 7) as f32 * 0.003)
            .clamp(0.06, 0.98),
        (base.green * base_mix
            + random.green * random_mix
            + rng.next_f32(-0.06, 0.06)
            + phase_index as f32 * 0.003)
            .clamp(0.06, 0.98),
        (base.blue * base_mix
            + random.blue * random_mix
            + rng.next_f32(-0.06, 0.06)
            + slot as f32 * 0.004)
            .clamp(0.06, 0.98),
        1.0,
    );
    (Tint::new(start, end, rng.next_f32(0.18, 0.42)), end)
}

fn make_bench_translate(
    entity_index: usize,
    phase_index: usize,
    _slot: usize,
    rng: &mut SplitMix64,
) -> Translate {
    let base = Vec3::new(
        entity_index as f32 * 0.015 + phase_index as f32 * 0.10,
        0.0,
        (entity_index % 17) as f32 * 0.03,
    );
    let delta = Vec3::new(rng.next_f32(-1.2, 1.4), 0.0, rng.next_f32(-1.0, 1.0));
    Translate::new(
        base,
        Vec3::new(base.x + delta.x, base.y + delta.y, base.z + delta.z),
        rng.next_f32(0.04, 0.12),
    )
}

fn make_bench_rotate(
    entity_index: usize,
    phase_index: usize,
    slot: usize,
    rng: &mut SplitMix64,
) -> Rotate {
    let start_yaw = entity_index as f32 * 2.5 + phase_index as f32 * 9.0 + slot as f32 * 17.5;
    let delta_yaw = rng.next_f32(40.0, 180.0);
    Rotate::new(
        Quat::from_rotation_y(start_yaw.to_radians()),
        Quat::from_rotation_y((start_yaw + delta_yaw).to_radians()),
        rng.next_f32(4.0, 12.0),
    )
}

fn make_bench_scale(
    entity_index: usize,
    phase_index: usize,
    slot: usize,
    rng: &mut SplitMix64,
) -> Scale {
    let base = Vec3::splat(1.0 + (entity_index % 11) as f32 * 0.02 + phase_index as f32 * 0.01);
    let delta = Vec3::new(
        rng.next_f32(-0.20, 0.30) + slot as f32 * 0.03,
        rng.next_f32(-0.20, 0.30),
        rng.next_f32(-0.20, 0.30),
    );
    let end = Vec3::new(base.x + delta.x, base.y + delta.y, base.z + delta.z);
    let end = Vec3::new(end.x.max(0.2), end.y.max(0.2), end.z.max(0.2));
    Scale::new(base, end, rng.next_f32(0.01, 0.05))
}

fn make_bench_tint(
    entity_index: usize,
    phase_index: usize,
    slot: usize,
    rng: &mut SplitMix64,
) -> Tint {
    let warm = (entity_index as f32 * 0.013 + phase_index as f32 * 0.05 + slot as f32 * 0.09)
        .sin()
        .abs();
    let start = Color::srgb(
        0.15 + warm * 0.55,
        0.20 + rng.next_f32(0.0, 0.6),
        0.25 + rng.next_f32(0.0, 0.6),
    );
    let end = Color::srgb(
        rng.next_f32(0.1, 1.0),
        rng.next_f32(0.1, 1.0),
        rng.next_f32(0.1, 1.0),
    );
    Tint::new(start, end, rng.next_f32(0.08, 0.25))
}

fn palette_color(entity_index: usize, row: usize, col: usize) -> Color {
    let mut rng = SplitMix64::new(seed_for(entity_index, row ^ col, 0));
    Color::srgb(
        0.12 + rng.next_f32(0.0, 0.60),
        0.16 + rng.next_f32(0.0, 0.55),
        0.14 + rng.next_f32(0.0, 0.60),
    )
}

fn color_to_array(color: Color) -> [f32; 4] {
    let linear = color.to_linear();
    [linear.red, linear.green, linear.blue, linear.alpha]
}

fn grid_dimensions(entity_count: usize) -> (usize, usize) {
    let columns = (entity_count as f32).sqrt().ceil() as usize;
    let columns = columns.max(1);
    let rows = entity_count.div_ceil(columns);
    (columns, rows.max(1))
}

fn seed_for(entity_index: usize, phase_index: usize, generation: u64) -> u64 {
    ((entity_index as u64 + 1) << 32)
        ^ ((phase_index as u64 + 1) << 1)
        ^ generation.wrapping_mul(0x9E3779B97F4A7C15)
        ^ 0xD1B54A32D192ED03
}

fn random_visual_target(
    entity_index: usize,
    phase_index: usize,
    start: Vec3,
    rng: &mut SplitMix64,
) -> Vec3 {
    let distance =
        rng.next_f32(4.0, 10.5) + (entity_index % 13) as f32 * 0.08 + phase_index as f32 * 0.22;

    start + random_direction(rng) * distance
}

fn rotation_towards_point(origin: Vec3, target: Vec3, fallback: Quat) -> Quat {
    let offset = target - origin;
    let horizontal = Vec2::new(offset.x, offset.z);

    if horizontal.length_squared() <= 0.0001 {
        return fallback;
    }

    Quat::from_rotation_y(horizontal.x.atan2(horizontal.y))
}

fn random_direction(rng: &mut SplitMix64) -> Vec3 {
    let mut direction = Vec3::new(rng.next_f32(-1.0, 1.0), 0.0, rng.next_f32(-1.0, 1.0));

    if direction.length_squared() < 0.0001 {
        direction = Vec3::new(1.0, 0.0, 0.0);
    }

    direction.normalize()
}

fn signed_offset(rng: &mut SplitMix64, min: f32, max: f32) -> f32 {
    let value = rng.next_f32(min, max);
    if rng.next_u64() & 1 == 0 {
        -value
    } else {
        value
    }
}

fn visual_base_color(entity_index: usize, layout: VisualLayout) -> Color {
    let row = entity_index / layout.columns;
    let col = entity_index % layout.columns;
    palette_color(entity_index, row, col)
}

fn visual_spawn_position(entity_index: usize, layout: VisualLayout, spawn_seed: u64) -> Vec3 {
    if entity_index < layout.base_count {
        return layout.position_for(entity_index);
    }

    let mut rng = SplitMix64::new(seed_for(entity_index, 0, spawn_seed));
    let angle = rng.next_f32(0.0, std::f32::consts::TAU);
    let inner_radius = layout.columns as f32 * layout.spacing * 0.78;
    let outer_radius = layout.columns as f32 * layout.spacing * 2.05;
    let radius = rng.next_f32(inner_radius, outer_radius);
    Vec3::new(angle.cos() * radius, layout.height, angle.sin() * radius)
}

fn build_visual_bundle(
    entity_index: usize,
    layout: VisualLayout,
    spawn_assets: &VisualSpawnAssets,
    generation: u64,
    spawn_seed: u64,
) -> Result<VisualBundle, BehaviorError> {
    let position = visual_spawn_position(entity_index, layout, spawn_seed);
    let base_color = visual_base_color(entity_index, layout);
    let plan = build_visual_plan(
        entity_index,
        VisualPhaseState::new(position, Quat::IDENTITY, Vec3::ONE, base_color),
        base_color,
        generation,
    )?;

    Ok((
        Name::new(format!("Visual Cube {entity_index:05}")),
        DemoCube,
        MeshTag(entity_index as u32),
        Mesh3d(spawn_assets.cube_mesh.clone()),
        MeshMaterial3d(spawn_assets.visual_material.clone()),
        Transform::from_translation(position),
        VisualGeneration(generation),
        inactive_translate(position),
        inactive_rotate(),
        inactive_scale(),
        inactive_tint(base_color),
        plan,
    ))
}

pub(crate) fn seed_visual_population(
    mut population: ResMut<VisualPopulation>,
    mut color_buffer: ResMut<InstanceColorBuffer>,
    cubes: Query<(Entity, &MeshTag), With<DemoCube>>,
) {
    let mut entities: Vec<(u32, Entity)> =
        cubes.iter().map(|(entity, tag)| (tag.0, entity)).collect();
    entities.sort_unstable_by_key(|(tag, _)| *tag);

    population.entities.clear();
    population
        .entities
        .extend(entities.into_iter().map(|(_, entity)| entity));
    color_buffer.len = population.entities.len();
}

pub(crate) fn add_visual_entities(world: &mut World, amount: usize) {
    if amount == 0 {
        return;
    }

    let layout = *world.resource::<VisualLayout>();
    let spawn_assets = world.resource::<VisualSpawnAssets>().clone();
    let current_len = world.resource::<VisualPopulation>().len();
    let target_len = current_len + amount;
    let spawn_count = amount;
    let spawn_seed = {
        let mut sequence = world.resource_mut::<VisualSpawnSequence>();
        let seed = sequence.0;
        sequence.0 = sequence.0.wrapping_add(1);
        seed
    };

    ensure_visual_color_capacity(world, target_len);

    let mut bundles = Vec::with_capacity(spawn_count);
    for entity_index in current_len..current_len + spawn_count {
        match build_visual_bundle(entity_index, layout, &spawn_assets, 0, spawn_seed) {
            Ok(bundle) => bundles.push(bundle),
            Err(error) => {
                panic!("failed to build visual entity bundle for entity {entity_index}: {error}");
            }
        }
    }

    let spawned: Vec<Entity> = world.spawn_batch(bundles).collect();

    {
        let mut population = world.resource_mut::<VisualPopulation>();
        population.entities.extend(spawned);
    }

    world.resource_mut::<InstanceColorBuffer>().len = current_len + spawn_count;
}

fn ensure_visual_color_capacity(world: &mut World, min_capacity: usize) {
    let (handle, current_capacity, visual_material) = {
        let color_buffer = world.resource::<InstanceColorBuffer>();
        let spawn_assets = world.resource::<VisualSpawnAssets>();
        (
            color_buffer.handle.clone(),
            color_buffer.capacity,
            spawn_assets.visual_material.clone(),
        )
    };

    if min_capacity <= current_capacity {
        return;
    }

    let next_capacity = min_capacity.next_power_of_two();
    {
        let mut buffers = world.resource_mut::<Assets<ShaderBuffer>>();
        if let Some(mut buffer) = buffers.get_mut(&handle) {
            buffer.set_data(vec![[0.0, 0.0, 0.0, 1.0]; next_capacity]);
        };
    }

    {
        let mut materials = world.resource_mut::<Assets<VisualMaterial>>();
        if let Some(mut material) = materials.get_mut(&visual_material) {
            material.extension.colors = handle;
        };
    }

    world.resource_mut::<InstanceColorBuffer>().capacity = next_capacity;
}

pub(crate) fn remove_visual_entities(world: &mut World, amount: usize) {
    if amount == 0 {
        return;
    }

    let (new_len, removed) = {
        let mut population = world.resource_mut::<VisualPopulation>();
        let current_len = population.len();
        let remove_count = amount.min(current_len);

        if remove_count == 0 {
            return;
        }

        let new_len = current_len - remove_count;
        let removed = population.entities.split_off(new_len);
        (new_len, removed)
    };

    for entity in removed {
        world.despawn(entity);
    }

    world.resource_mut::<InstanceColorBuffer>().len = new_len;
}

#[allow(clippy::type_complexity)]
pub(crate) fn restart_visual_plans(
    mut completed: ResMut<PlanCompletionQueue>,
    mut work_queue: ResMut<PlanWorkQueue>,
    layout: Res<VisualLayout>,
    mut plans: Query<
        (
            Entity,
            &MeshTag,
            &mut Plan,
            &mut VisualGeneration,
            &mut Transform,
            &mut Tint,
        ),
        With<DemoCube>,
    >,
) {
    for entity in completed.drain() {
        let Ok((_, mesh_tag, mut plan, mut generation, transform, tint)) = plans.get_mut(entity)
        else {
            continue;
        };

        if plan.state().is_terminal() && plan.state() != PlanState::Success {
            panic!(
                "visual plan on entity {entity:?} entered terminal failure state {state:?}",
                state = plan.state()
            );
        }

        if plan.state() != PlanState::Success {
            continue;
        }

        let entity_index = mesh_tag.0 as usize;
        let base_color = visual_base_color(entity_index, *layout);
        generation.0 = generation.0.wrapping_add(1);

        let state = VisualPhaseState::new(
            transform.translation,
            transform.rotation,
            transform.scale,
            tint.current_color(),
        );

        match build_visual_plan(entity_index, state, base_color, generation.0) {
            Ok(next_plan) => {
                *plan = next_plan;
                work_queue.enqueue(entity);
            }
            Err(error) => {
                panic!("failed to rebuild looping visual plan for entity {entity:?}: {error}");
            }
        }
    }
}

#[allow(clippy::type_complexity)]
pub(crate) fn restart_looping_plans(
    mut completed: ResMut<PlanCompletionQueue>,
    mut work_queue: ResMut<PlanWorkQueue>,
    mut plans: Query<
        (
            Entity,
            &mut Plan,
            &mut BenchPosition,
            &mut BenchRotation,
            &mut BenchScale,
            &mut BenchColor,
        ),
        With<BenchEntity>,
    >,
    mut stats: ResMut<BenchStats>,
) {
    let mut restarted = 0u64;

    for entity in completed.drain() {
        let Ok((entity, mut plan, mut position, mut rotation, mut scale, mut color)) =
            plans.get_mut(entity)
        else {
            continue;
        };

        if plan.state().is_terminal() && plan.state() != PlanState::Success {
            panic!(
                "benchmark plan on entity {entity:?} entered terminal failure state {state:?}",
                state = plan.state()
            );
        }

        if plan.state() != PlanState::Success {
            continue;
        }

        position.0 = Vec3::ZERO;
        rotation.0 = Quat::IDENTITY;
        scale.0 = Vec3::splat(1.0);
        color.0 = Color::WHITE;
        plan.reset_runtime()
            .expect("completed plans must be resettable");
        work_queue.enqueue(entity);
        restarted += 1;
    }

    if restarted > 0 {
        stats.loops_completed += restarted;
        stats.loops_since_report += restarted;
    }
}
