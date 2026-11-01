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

use super::behaviors::{Rotate, Scale, Tint, Translate};
use super::config::BenchConfig;
use super::util::SplitMix64;

#[path = "scene/bench.rs"]
mod bench;
#[path = "scene/visual_plan.rs"]
mod visual_plan;

#[allow(unused_imports)]
pub(crate) use bench::{
    prepare_bench_setup, prepare_preloaded_bench_setup, restart_looping_plans, setup_bench,
    setup_bench_preloaded, setup_bench_world, setup_bench_world_preloaded, BenchColor, BenchEntity,
    BenchPosition, BenchRotation, BenchScale, PreparedBenchSetup, PreparedPreloadedBenchSetup,
};
use visual_plan::{build_visual_plan, VisualPhaseState};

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

struct PreparedVisualScene {
    layout: VisualLayout,
    color_buffer: InstanceColorBuffer,
    spawn_assets: VisualSpawnAssets,
    bundles: Vec<VisualBundle>,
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
    color_buffer.buffer_usage |= BufferUsages::COPY_DST;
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
        buffer.clear();
        buffer.extend(colors);
    }

    Ok(PreparedVisualScene {
        layout,
        color_buffer: InstanceColorBuffer::new(color_buffer_handle, entity_count, entity_count),
        spawn_assets,
        bundles,
    })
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
        MeshTag::new(entity_index as u32),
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
    let mut entities: Vec<(u32, Entity)> = cubes
        .iter()
        .map(|(entity, tag)| (tag.value, entity))
        .collect();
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
            buffer.clear();
            buffer.extend(vec![[0.0, 0.0, 0.0, 1.0]; next_capacity]);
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

        let entity_index = mesh_tag.value as usize;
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
