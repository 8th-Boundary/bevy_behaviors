use bevy::{
    mesh::MeshTag,
    pbr::{ExtendedMaterial, MaterialExtension, OpaqueRendererMethod},
    prelude::*,
    reflect::TypePath,
    render::{
        render_resource::{AsBindGroup, BufferUsages},
        storage::ShaderStorageBuffer,
    },
    shader::ShaderRef,
};
use bevy_behaviors::prelude::*;
use smallvec::SmallVec;

use super::behaviors::{Rotate, Scale, Tint, Translate};
use super::config::BenchConfig;
use super::stats::BenchStats;
use super::util::SplitMix64;

const VISUAL_ENTITY_COUNT: usize = 10_000;
const INSTANCE_COLOR_SHADER: &str = "embedded://stress/shaders/instance_color.wgsl";

#[derive(Component)]
pub(crate) struct DemoCube;

#[derive(Resource, Clone, Copy, Debug)]
pub(crate) struct VisualLayout {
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

#[derive(Resource, Debug)]
pub(crate) struct InstanceColorBuffer {
    pub(crate) handle: Handle<ShaderStorageBuffer>,
}

impl InstanceColorBuffer {
    pub(crate) fn new(handle: Handle<ShaderStorageBuffer>) -> Self {
        Self { handle }
    }
}

pub(crate) type VisualMaterial = ExtendedMaterial<StandardMaterial, InstanceColorExtension>;

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone, Default)]
pub(crate) struct InstanceColorExtension {
    #[storage(100, read_only)]
    colors: Handle<ShaderStorageBuffer>,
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
pub(crate) enum VisualEntry {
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
    BehaviorPlan,
);

struct PreparedVisualScene {
    translate_id: BehaviorId,
    rotate_id: BehaviorId,
    scale_id: BehaviorId,
    tint_id: BehaviorId,
    layout: VisualLayout,
    color_buffer: InstanceColorBuffer,
    bundles: Vec<VisualBundle>,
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

type BenchBundle = (
    BenchEntity,
    BenchPosition,
    BenchRotation,
    BenchScale,
    BenchColor,
    BehaviorPlan,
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
    BehaviorPlan,
);

pub(crate) struct PreparedBenchSetup {
    translate_id: BehaviorId,
    rotate_id: BehaviorId,
    scale_id: BehaviorId,
    tint_id: BehaviorId,
    pub(crate) bundles: Vec<BenchBundle>,
}

pub(crate) struct PreparedPreloadedBenchSetup {
    translate_id: BehaviorId,
    rotate_id: BehaviorId,
    scale_id: BehaviorId,
    tint_id: BehaviorId,
    pub(crate) bundles: Vec<PreloadedBenchBundle>,
}

pub(crate) fn setup_scene(
    mut commands: Commands,
    mut registry: ResMut<BehaviorRegistry>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut visual_materials: ResMut<Assets<VisualMaterial>>,
    mut color_buffers: ResMut<Assets<ShaderStorageBuffer>>,
) {
    if let Err(error) = setup_scene_impl(
        &mut commands,
        &mut registry,
        &mut meshes,
        &mut materials,
        &mut visual_materials,
        &mut color_buffers,
    ) {
        panic!("failed to seed visual behaviors demo: {error}");
    }
}

fn setup_scene_impl(
    commands: &mut Commands,
    registry: &mut BehaviorRegistry,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    visual_materials: &mut Assets<VisualMaterial>,
    color_buffers: &mut Assets<ShaderStorageBuffer>,
) -> Result<(), BehaviorError> {
    let PreparedVisualScene {
        translate_id,
        rotate_id,
        scale_id,
        tint_id,
        layout,
        color_buffer,
        bundles,
    } = prepare_visual_scene(registry, meshes, visual_materials, color_buffers)?;

    commands.insert_resource(ClearColor(Color::srgb(0.53, 0.79, 0.96)));
    commands.insert_resource(layout);
    commands.insert_resource(color_buffer);

    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 120.0, 145.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    commands.spawn((
        DirectionalLight {
            illuminance: 16_000.0,
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(-90.0, 110.0, 35.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    let plane_mesh = meshes.add(Plane3d::new(Vec3::Y, Vec2::splat(140.0)));
    let plane_material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.12, 0.46, 0.16),
        perceptual_roughness: 1.0,
        metallic: 0.0,
        ..default()
    });

    commands.spawn((Mesh3d(plane_mesh), MeshMaterial3d(plane_material)));
    commands.spawn_batch(bundles);

    println!(
        "registered behaviors: Translate={}, Rotate={}, Scale={}, Tint={}",
        translate_id, rotate_id, scale_id, tint_id
    );
    println!("spawned {} visual entities", VISUAL_ENTITY_COUNT);

    Ok(())
}

fn prepare_visual_scene(
    registry: &mut BehaviorRegistry,
    meshes: &mut Assets<Mesh>,
    visual_materials: &mut Assets<VisualMaterial>,
    color_buffers: &mut Assets<ShaderStorageBuffer>,
) -> Result<PreparedVisualScene, BehaviorError> {
    let translate_id = registry.register::<Translate>()?;
    let rotate_id = registry.register::<Rotate>()?;
    let scale_id = registry.register::<Scale>()?;
    let tint_id = registry.register::<Tint>()?;

    let cube_mesh = meshes.add(Cuboid::new(0.78, 0.78, 0.78));
    let (columns, rows) = grid_dimensions(VISUAL_ENTITY_COUNT);
    let spacing = 1.30;
    let origin_x = -((columns as f32 - 1.0) * spacing) * 0.5;
    let origin_z = -((rows as f32 - 1.0) * spacing) * 0.5;
    let layout = VisualLayout {
        columns,
        spacing,
        origin_x,
        origin_z,
        height: 0.39,
    };

    let mut bundles = Vec::with_capacity(VISUAL_ENTITY_COUNT);
    let mut phase_entries = SmallVec::<[VisualEntry; 4]>::new();
    let mut colors = Vec::with_capacity(VISUAL_ENTITY_COUNT);
    let mut color_buffer =
        ShaderStorageBuffer::from(vec![[0.0, 0.0, 0.0, 1.0]; VISUAL_ENTITY_COUNT]);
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

    for entity_index in 0..VISUAL_ENTITY_COUNT {
        let row = entity_index / columns;
        let col = entity_index % columns;
        let position = layout.position_for(entity_index);
        let base_color = palette_color(entity_index, row, col);
        let transform = Transform::from_translation(position);
        colors.push(color_to_array(base_color));
        let plan = build_visual_plan(
            entity_index,
            position,
            base_color,
            0,
            registry,
            &mut phase_entries,
        )?;

        bundles.push((
            Name::new(format!("Visual Cube {entity_index:05}")),
            DemoCube,
            MeshTag(entity_index as u32),
            Mesh3d(cube_mesh.clone()),
            MeshMaterial3d(visual_material.clone()),
            transform,
            VisualGeneration(0),
            inactive_translate(),
            inactive_rotate(),
            inactive_scale(),
            inactive_tint(),
            BehaviorPlan::new(plan),
        ));
    }

    if let Some(buffer) = color_buffers.get_mut(&color_buffer_handle) {
        buffer.set_data(colors);
    }

    Ok(PreparedVisualScene {
        translate_id,
        rotate_id,
        scale_id,
        tint_id,
        layout,
        color_buffer: InstanceColorBuffer::new(color_buffer_handle),
        bundles,
    })
}

fn build_visual_plan(
    entity_index: usize,
    position: Vec3,
    base_color: Color,
    generation: u64,
    registry: &BehaviorRegistry,
    phase_entries: &mut SmallVec<[VisualEntry; 4]>,
) -> Result<Plan, BehaviorError> {
    let mut plan = Plan::builder();
    let mut phase_rng = SplitMix64::new(seed_for(entity_index, 0, generation));
    let phase_count = 3 + phase_rng.next_usize(3);

    for phase_index in 0..phase_count {
        fill_visual_phase_entries(
            phase_entries,
            entity_index,
            phase_index,
            position,
            base_color,
            generation,
        );
        plan.phase(|phase| {
            for entry in phase_entries.drain(..) {
                match entry {
                    VisualEntry::Translate(value) => {
                        phase.add_with_registry(registry, value)?;
                    }
                    VisualEntry::Rotate(value) => {
                        phase.add_with_registry(registry, value)?;
                    }
                    VisualEntry::Scale(value) => {
                        phase.add_with_registry(registry, value)?;
                    }
                    VisualEntry::Tint(value) => {
                        phase.add_with_registry(registry, value)?;
                    }
                }
            }

            Ok(())
        })?;
    }

    plan.build()
}

fn fill_visual_phase_entries(
    entries: &mut SmallVec<[VisualEntry; 4]>,
    entity_index: usize,
    phase_index: usize,
    position: Vec3,
    base_color: Color,
    generation: u64,
) {
    entries.clear();
    let mut rng = SplitMix64::new(seed_for(entity_index, phase_index, generation));
    let mut kinds = SmallVec::<[VisualKind; 4]>::new();
    kinds.push(VisualKind::Translate);
    kinds.push(VisualKind::Rotate);
    kinds.push(VisualKind::Scale);
    kinds.push(VisualKind::Tint);
    rng.shuffle(kinds.as_mut_slice());

    for (slot, kind) in kinds.into_iter().enumerate() {
        entries.push(match kind {
            VisualKind::Translate => VisualEntry::Translate(make_visual_translate(
                position,
                entity_index,
                phase_index,
                slot,
                &mut rng,
            )),
            VisualKind::Rotate => VisualEntry::Rotate(make_visual_rotate(
                entity_index,
                phase_index,
                slot,
                &mut rng,
            )),
            VisualKind::Scale => {
                VisualEntry::Scale(make_visual_scale(entity_index, phase_index, slot, &mut rng))
            }
            VisualKind::Tint => VisualEntry::Tint(make_visual_tint(
                base_color,
                entity_index,
                phase_index,
                slot,
                &mut rng,
            )),
        });
    }
}

fn make_visual_translate(
    position: Vec3,
    entity_index: usize,
    phase_index: usize,
    slot: usize,
    rng: &mut SplitMix64,
) -> Translate {
    let base = position
        + Vec3::new(
            (entity_index % 7) as f32 * 0.10 + phase_index as f32 * 0.18,
            slot as f32 * 0.28,
            (entity_index % 13) as f32 * 0.07,
        );
    let delta = Vec3::new(
        rng.next_f32(-2.25, 2.25),
        rng.next_f32(-0.80, 1.15),
        rng.next_f32(-2.25, 2.25),
    );
    Translate::new(base, base + delta, rng.next_f32(0.55, 1.55))
}

fn make_visual_rotate(
    entity_index: usize,
    phase_index: usize,
    slot: usize,
    rng: &mut SplitMix64,
) -> Rotate {
    let start_yaw = entity_index as f32 * 1.5 + phase_index as f32 * 13.0 + slot as f32 * 29.0;
    let delta_yaw = rng.next_f32(90.0, 240.0);
    Rotate::new(
        Quat::from_rotation_y(start_yaw.to_radians()),
        Quat::from_rotation_y((start_yaw + delta_yaw).to_radians()),
        rng.next_f32(80.0, 160.0),
    )
}

fn make_visual_scale(
    entity_index: usize,
    phase_index: usize,
    slot: usize,
    rng: &mut SplitMix64,
) -> Scale {
    let base = Vec3::splat(1.0 + (entity_index % 9) as f32 * 0.02 + phase_index as f32 * 0.01);
    let delta = Vec3::new(
        rng.next_f32(-0.28, 0.48) + slot as f32 * 0.03,
        rng.next_f32(-0.28, 0.48),
        rng.next_f32(-0.28, 0.48),
    );
    let end = Vec3::new(base.x + delta.x, base.y + delta.y, base.z + delta.z);
    let end = Vec3::new(end.x.max(0.25), end.y.max(0.25), end.z.max(0.25));
    Scale::new(base, end, rng.next_f32(0.55, 1.15))
}

fn make_visual_tint(
    base_color: Color,
    entity_index: usize,
    phase_index: usize,
    slot: usize,
    rng: &mut SplitMix64,
) -> Tint {
    let start = base_color;
    let end = Color::srgb(
        rng.next_f32(0.08, 0.88),
        rng.next_f32(0.08, 0.88),
        rng.next_f32(0.08, 0.88),
    );
    let speed = rng.next_f32(0.32, 0.75)
        + (entity_index % 5) as f32 * 0.01
        + phase_index as f32 * 0.005
        + slot as f32 * 0.0025;
    Tint::new(start, end, speed)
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
    let rows = (entity_count + columns - 1) / columns;
    (columns, rows.max(1))
}

#[allow(dead_code)]
pub(crate) fn setup_bench(
    mut commands: Commands,
    mut registry: ResMut<BehaviorRegistry>,
    config: Res<BenchConfig>,
) {
    if let Err(error) = setup_bench_impl(&mut commands, &mut registry, &config, true) {
        panic!("failed to seed behaviors stress bench: {error}");
    }
}

#[allow(dead_code)]
pub(crate) fn setup_bench_world(world: &mut World) {
    let config = *world.resource::<BenchConfig>();
    let PreparedBenchSetup {
        translate_id,
        rotate_id,
        scale_id,
        tint_id,
        bundles,
    } = {
        let mut registry = world.resource_mut::<BehaviorRegistry>();
        match prepare_bench_setup(&mut registry, &config) {
            Ok(setup) => setup,
            Err(error) => panic!("failed to seed behaviors stress bench: {error}"),
        }
    };

    world.spawn_batch(bundles);

    println!(
        "registered behaviors: Translate={}, Rotate={}, Scale={}, Tint={}",
        translate_id, rotate_id, scale_id, tint_id
    );
    println!("spawned {} benchmark entities", config.entities);
}

#[allow(dead_code)]
pub(crate) fn setup_bench_preloaded(
    mut commands: Commands,
    mut registry: ResMut<BehaviorRegistry>,
    config: Res<BenchConfig>,
) {
    if let Err(error) = setup_bench_preloaded_impl(&mut commands, &mut registry, &config, true) {
        panic!("failed to seed behaviors stress bench: {error}");
    }
}

#[allow(dead_code)]
pub(crate) fn setup_bench_world_preloaded(world: &mut World) {
    let config = *world.resource::<BenchConfig>();
    let PreparedPreloadedBenchSetup {
        translate_id,
        rotate_id,
        scale_id,
        tint_id,
        bundles,
    } = {
        let mut registry = world.resource_mut::<BehaviorRegistry>();
        match prepare_preloaded_bench_setup(&mut registry, &config) {
            Ok(setup) => setup,
            Err(error) => panic!("failed to seed preloaded behaviors stress bench: {error}"),
        }
    };

    world.spawn_batch(bundles);

    println!(
        "registered behaviors: Translate={}, Rotate={}, Scale={}, Tint={}",
        translate_id, rotate_id, scale_id, tint_id
    );
    println!("spawned {} preloaded benchmark entities", config.entities);
}

fn setup_bench_impl(
    commands: &mut Commands,
    registry: &mut BehaviorRegistry,
    config: &BenchConfig,
    log: bool,
) -> Result<(), BehaviorError> {
    let PreparedBenchSetup {
        translate_id,
        rotate_id,
        scale_id,
        tint_id,
        bundles,
    } = prepare_bench_setup(registry, config)?;

    commands.spawn_batch(bundles);

    if log {
        println!(
            "registered behaviors: Translate={}, Rotate={}, Scale={}, Tint={}",
            translate_id, rotate_id, scale_id, tint_id
        );
        println!("spawned {} benchmark entities", config.entities);
    }

    Ok(())
}

fn setup_bench_preloaded_impl(
    commands: &mut Commands,
    registry: &mut BehaviorRegistry,
    config: &BenchConfig,
    log: bool,
) -> Result<(), BehaviorError> {
    let PreparedPreloadedBenchSetup {
        translate_id,
        rotate_id,
        scale_id,
        tint_id,
        bundles,
    } = prepare_preloaded_bench_setup(registry, config)?;

    commands.spawn_batch(bundles);

    if log {
        println!(
            "registered behaviors: Translate={}, Rotate={}, Scale={}, Tint={}",
            translate_id, rotate_id, scale_id, tint_id
        );
        println!("spawned {} preloaded benchmark entities", config.entities);
    }

    Ok(())
}

pub(crate) fn prepare_bench_setup(
    registry: &mut BehaviorRegistry,
    config: &BenchConfig,
) -> Result<PreparedBenchSetup, BehaviorError> {
    let translate_id = registry.register::<Translate>()?;
    let rotate_id = registry.register::<Rotate>()?;
    let scale_id = registry.register::<Scale>()?;
    let tint_id = registry.register::<Tint>()?;

    let mut bundles = Vec::with_capacity(config.entities);

    for entity_index in 0..config.entities {
        let position = BenchPosition(Vec3::ZERO);
        let rotation = BenchRotation(Quat::IDENTITY);
        let scale = BenchScale(Vec3::splat(1.0));
        let color = BenchColor(Color::WHITE);
        let mut phase_entries = SmallVec::<[BenchEntry; 4]>::new();
        let plan = build_plan(entity_index, config, registry, &mut phase_entries)?;
        let phase_index = if config.offset == 0 {
            0
        } else {
            entity_index.wrapping_mul(config.offset) % config.phases
        };

        let mut queue_plan = BehaviorPlan::new(plan);
        queue_plan.phase_index = phase_index;

        bundles.push((BenchEntity, position, rotation, scale, color, queue_plan));
    }

    Ok(PreparedBenchSetup {
        translate_id,
        rotate_id,
        scale_id,
        tint_id,
        bundles,
    })
}

pub(crate) fn prepare_preloaded_bench_setup(
    registry: &mut BehaviorRegistry,
    config: &BenchConfig,
) -> Result<PreparedPreloadedBenchSetup, BehaviorError> {
    let translate_id = registry.register::<Translate>()?;
    let rotate_id = registry.register::<Rotate>()?;
    let scale_id = registry.register::<Scale>()?;
    let tint_id = registry.register::<Tint>()?;

    let mut bundles = Vec::with_capacity(config.entities);

    for entity_index in 0..config.entities {
        let position = BenchPosition(Vec3::ZERO);
        let rotation = BenchRotation(Quat::IDENTITY);
        let scale = BenchScale(Vec3::splat(1.0));
        let color = BenchColor(Color::WHITE);
        let mut phase_entries = SmallVec::<[BenchEntry; 4]>::new();
        let plan = build_plan(entity_index, config, registry, &mut phase_entries)?;
        let phase_index = if config.offset == 0 {
            0
        } else {
            entity_index.wrapping_mul(config.offset) % config.phases
        };

        let mut queue_plan = BehaviorPlan::new(plan);
        queue_plan.phase_index = phase_index;

        bundles.push((
            BenchEntity,
            position,
            rotation,
            scale,
            color,
            inactive_translate(),
            inactive_rotate(),
            inactive_scale(),
            inactive_tint(),
            queue_plan,
        ));
    }

    Ok(PreparedPreloadedBenchSetup {
        translate_id,
        rotate_id,
        scale_id,
        tint_id,
        bundles,
    })
}

fn build_plan(
    entity_index: usize,
    config: &BenchConfig,
    registry: &BehaviorRegistry,
    phase_entries: &mut SmallVec<[BenchEntry; 4]>,
) -> Result<Plan, BehaviorError> {
    let mut plan = Plan::builder();

    for phase_index in 0..config.phases {
        fill_phase_entries(phase_entries, entity_index, phase_index, config);
        plan.phase(|phase| {
            for entry in phase_entries.drain(..) {
                match entry {
                    BenchEntry::Translate(value) => {
                        phase.add_with_registry(registry, value)?;
                    }
                    BenchEntry::Rotate(value) => {
                        phase.add_with_registry(registry, value)?;
                    }
                    BenchEntry::Scale(value) => {
                        phase.add_with_registry(registry, value)?;
                    }
                    BenchEntry::Tint(value) => {
                        phase.add_with_registry(registry, value)?;
                    }
                }
            }

            Ok(())
        })?;
    }

    plan.build()
}

fn fill_phase_entries(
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
            BenchKind::Translate => {
                BenchEntry::Translate(make_translate(entity_index, phase_index, slot, &mut rng))
            }
            BenchKind::Rotate => {
                BenchEntry::Rotate(make_rotate(entity_index, phase_index, slot, &mut rng))
            }
            BenchKind::Scale => {
                BenchEntry::Scale(make_scale(entity_index, phase_index, slot, &mut rng))
            }
            BenchKind::Tint => {
                BenchEntry::Tint(make_tint(entity_index, phase_index, slot, &mut rng))
            }
        });
    }
}

fn inactive_translate() -> Translate {
    Translate::new(Vec3::ZERO, Vec3::ZERO, 0.0)
}

fn inactive_rotate() -> Rotate {
    Rotate::new(Quat::IDENTITY, Quat::IDENTITY, 0.0)
}

fn inactive_scale() -> Scale {
    Scale::new(Vec3::splat(1.0), Vec3::splat(1.0), 0.0)
}

fn inactive_tint() -> Tint {
    Tint::new(Color::WHITE, Color::WHITE, 0.0)
}

fn make_translate(
    entity_index: usize,
    phase_index: usize,
    slot: usize,
    rng: &mut SplitMix64,
) -> Translate {
    let base = Vec3::new(
        entity_index as f32 * 0.015 + phase_index as f32 * 0.10,
        slot as f32 * 0.25,
        (entity_index % 17) as f32 * 0.03,
    );
    let delta = Vec3::new(
        rng.next_f32(-1.2, 1.4),
        rng.next_f32(-0.6, 0.8),
        rng.next_f32(-1.0, 1.0),
    );
    Translate::new(
        base,
        Vec3::new(base.x + delta.x, base.y + delta.y, base.z + delta.z),
        rng.next_f32(0.04, 0.12),
    )
}

fn make_rotate(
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

fn make_scale(entity_index: usize, phase_index: usize, slot: usize, rng: &mut SplitMix64) -> Scale {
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

fn make_tint(entity_index: usize, phase_index: usize, slot: usize, rng: &mut SplitMix64) -> Tint {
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

fn seed_for(entity_index: usize, phase_index: usize, generation: u64) -> u64 {
    ((entity_index as u64 + 1) << 32)
        ^ ((phase_index as u64 + 1) << 1)
        ^ generation.wrapping_mul(0x9E3779B97F4A7C15)
        ^ 0xD1B54A32D192ED03
}

pub(crate) fn restart_visual_plans(
    mut completed: ResMut<BehaviorPlanCompletionQueue>,
    mut work_queue: ResMut<BehaviorPlanWorkQueue>,
    registry: Res<BehaviorRegistry>,
    layout: Res<VisualLayout>,
    mut phase_entries: Local<'_, SmallVec<[VisualEntry; 4]>>,
    mut plans: Query<(Entity, &MeshTag, &mut BehaviorPlan, &mut VisualGeneration), With<DemoCube>>,
) {
    for entity in completed.drain() {
        let Ok((_, mesh_tag, mut plan, mut generation)) = plans.get_mut(entity) else {
            continue;
        };

        match plan.state {
            BehaviorPlanState::Success => {
                let entity_index = mesh_tag.0 as usize;
                let row = entity_index / layout.columns;
                let col = entity_index % layout.columns;
                let position = layout.position_for(entity_index);
                let base_color = palette_color(entity_index, row, col);
                generation.0 = generation.0.wrapping_add(1);
                phase_entries.clear();

                match build_visual_plan(
                    entity_index,
                    position,
                    base_color,
                    generation.0,
                    &registry,
                    &mut phase_entries,
                ) {
                    Ok(next_plan) => {
                        plan.plan = next_plan;
                        plan.reset_runtime();
                        work_queue.enqueue(entity);
                    }
                    Err(error) => {
                        panic!(
                            "failed to rebuild looping visual plan for entity {entity:?}: {error}"
                        );
                    }
                }
            }
            BehaviorPlanState::Cancelled | BehaviorPlanState::Error => {
                panic!(
                    "visual plan on entity {entity:?} entered terminal failure state {state:?}",
                    state = plan.state
                );
            }
            _ => {}
        }
    }
}

pub(crate) fn restart_looping_plans(
    mut completed: ResMut<BehaviorPlanCompletionQueue>,
    mut work_queue: ResMut<BehaviorPlanWorkQueue>,
    mut plans: Query<(Entity, &mut BehaviorPlan), With<BenchEntity>>,
    mut stats: ResMut<BenchStats>,
) {
    let mut restarted = 0u64;

    for entity in completed.drain() {
        let Ok((entity, mut plan)) = plans.get_mut(entity) else {
            continue;
        };

        match plan.state {
            BehaviorPlanState::Success => {
                plan.reset_runtime();
                work_queue.enqueue(entity);
                restarted += 1;
            }
            BehaviorPlanState::Cancelled | BehaviorPlanState::Error => {
                panic!(
                    "benchmark plan on entity {entity:?} entered terminal failure state {state:?}",
                    state = plan.state
                );
            }
            _ => {}
        }
    }

    if restarted > 0 {
        stats.loops_completed += restarted;
        stats.loops_since_report += restarted;
    }
}
