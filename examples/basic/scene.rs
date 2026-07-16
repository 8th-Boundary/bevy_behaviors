use bevy::prelude::*;
use bevy_behaviors::prelude::*;

use super::behaviors::{Rotate, Scale, Tint, Translate};

#[derive(Component)]
pub(crate) struct DemoCube;

#[derive(Component)]
pub(crate) struct PrimaryDemoCube;

#[derive(Clone, Copy)]
enum DemoPlanKind {
    Primary,
    Sweep,
    Bloom,
}

impl DemoPlanKind {
    fn label(self) -> &'static str {
        match self {
            Self::Primary => "primary script",
            Self::Sweep => "sweep script",
            Self::Bloom => "bloom script",
        }
    }
}

pub(crate) fn setup_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if let Err(error) = setup_scene_impl(&mut commands, &mut meshes, &mut materials) {
        panic!("failed to seed behaviors demo: {error}");
    }
}

fn setup_scene_impl(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> Result<(), BehaviorError> {
    commands.insert_resource(ClearColor(Color::srgb(0.02, 0.03, 0.06)));
    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.55, 0.65, 0.85),
        brightness: 90.0,
        affects_lightmapped_meshes: true,
    });

    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(8.0, 5.5, 10.0).looking_at(Vec3::new(0.0, 1.25, 0.0), Vec3::Y),
    ));

    commands.spawn((
        DirectionalLight {
            illuminance: 14_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-6.0, 9.0, 5.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    commands.spawn((
        Mesh3d(meshes.add(Plane3d::new(Vec3::Y, Vec2::splat(20.0)))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.08, 0.09, 0.11),
            perceptual_roughness: 1.0,
            metallic: 0.0,
            ..default()
        })),
    ));

    let cube_mesh = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let cube_configs = [
        (
            "Primary Cube",
            Vec3::new(-4.0, 1.0, -1.4),
            Color::srgb(0.22, 0.75, 1.0),
            true,
            DemoPlanKind::Primary,
        ),
        (
            "Secondary Cube A",
            Vec3::new(-0.8, 1.0, 0.1),
            Color::srgb(1.0, 0.52, 0.24),
            false,
            DemoPlanKind::Sweep,
        ),
        (
            "Secondary Cube B",
            Vec3::new(2.8, 1.0, 1.45),
            Color::srgb(0.30, 0.90, 0.66),
            false,
            DemoPlanKind::Bloom,
        ),
    ];

    for (name, initial_translation, base_color, primary, plan_kind) in cube_configs {
        let material = materials.add(StandardMaterial {
            base_color,
            perceptual_roughness: 0.28,
            metallic: 0.08,
            reflectance: 0.02,
            ..default()
        });

        let plan = build_demo_plan(plan_kind, initial_translation, base_color)?;
        let entity = if primary {
            commands
                .spawn((
                    Name::new(name),
                    DemoCube,
                    PrimaryDemoCube,
                    Mesh3d(cube_mesh.clone()),
                    MeshMaterial3d(material),
                    Transform::from_translation(initial_translation),
                    plan,
                ))
                .id()
        } else {
            commands
                .spawn((
                    Name::new(name),
                    DemoCube,
                    Mesh3d(cube_mesh.clone()),
                    MeshMaterial3d(material),
                    Transform::from_translation(initial_translation),
                    plan,
                ))
                .id()
        };

        println!("spawned cube {name} with {}: {entity:?}", plan_kind.label());
    }

    Ok(())
}

fn build_demo_plan(
    kind: DemoPlanKind,
    initial_translation: Vec3,
    start_color: Color,
) -> Result<Plan, BehaviorError> {
    let phase_1_end = initial_translation + Vec3::new(1.8, 0.15, 0.45);
    let phase_2_end = initial_translation + Vec3::new(4.0, 0.30, 1.30);
    let phase_3_end = initial_translation + Vec3::new(4.9, 0.00, -1.05);
    let phase_4_end = initial_translation + Vec3::new(2.5, 0.45, -1.95);

    let rot_0 = Quat::from_rotation_y(0.0);
    let rot_120 = Quat::from_rotation_y(120.0_f32.to_radians());
    let rot_240 = Quat::from_rotation_y(240.0_f32.to_radians());
    let rot_30 = Quat::from_rotation_y(30.0_f32.to_radians());

    let scale_1 = Vec3::splat(1.0);
    let scale_145 = Vec3::splat(1.45);
    let scale_078 = Vec3::splat(0.78);

    let color_end = Color::srgb(1.0, 0.56, 0.16);
    let mut builder = PlanBuilder::new()
        .with_phase_capacity(5)
        .with_behavior_capacity(24)
        .with_data_capacity(1024);
    let mut translation = initial_translation;
    let mut rotation = rot_0;
    let mut scale = scale_1;
    let mut tint = start_color;

    match kind {
        DemoPlanKind::Primary => {
            append_demo_phase(
                &mut builder,
                &mut translation,
                phase_1_end,
                0.85,
                &mut rotation,
                rot_120,
                120.0,
                &mut scale,
                scale_145,
                1.10,
                &mut tint,
                color_end,
                0.80,
            )?;
            append_demo_phase(
                &mut builder,
                &mut translation,
                phase_2_end,
                0.70,
                &mut rotation,
                rot_240,
                150.0,
                &mut scale,
                scale_078,
                1.00,
                &mut tint,
                start_color,
                0.85,
            )?;
            append_demo_phase(
                &mut builder,
                &mut translation,
                phase_3_end,
                0.65,
                &mut rotation,
                rot_30,
                150.0,
                &mut scale,
                scale_145,
                1.05,
                &mut tint,
                color_end,
                0.80,
            )?;
            append_demo_phase(
                &mut builder,
                &mut translation,
                phase_4_end,
                0.65,
                &mut rotation,
                rot_120,
                150.0,
                &mut scale,
                scale_078,
                1.00,
                &mut tint,
                start_color,
                0.85,
            )?;
        }
        DemoPlanKind::Sweep => {
            let sweep_mid = initial_translation + Vec3::new(0.9, 0.55, 1.15);
            let sweep_turn = initial_translation + Vec3::new(-1.2, 0.25, 2.10);
            let sweep_finish = initial_translation + Vec3::new(1.7, 0.20, 2.80);
            let sweep_return = initial_translation + Vec3::new(0.3, 0.45, -0.55);

            translation = initial_translation;
            rotation = rot_120;
            scale = scale_1;
            tint = start_color;

            append_demo_phase(
                &mut builder,
                &mut translation,
                sweep_mid,
                1.10,
                &mut rotation,
                rot_240,
                180.0,
                &mut scale,
                scale_145,
                1.20,
                &mut tint,
                color_end,
                0.90,
            )?;
            append_demo_phase(
                &mut builder,
                &mut translation,
                sweep_turn,
                0.90,
                &mut rotation,
                rot_30,
                160.0,
                &mut scale,
                scale_078,
                1.10,
                &mut tint,
                start_color,
                0.90,
            )?;
            append_demo_phase(
                &mut builder,
                &mut translation,
                sweep_finish,
                0.75,
                &mut rotation,
                rot_120,
                150.0,
                &mut scale,
                scale_145,
                1.30,
                &mut tint,
                color_end,
                0.85,
            )?;
            append_demo_phase(
                &mut builder,
                &mut translation,
                sweep_return,
                0.80,
                &mut rotation,
                rot_240,
                150.0,
                &mut scale,
                scale_078,
                1.00,
                &mut tint,
                start_color,
                0.85,
            )?;
        }
        DemoPlanKind::Bloom => {
            let bloom_scale = Vec3::splat(1.45);
            let bloom_slide = initial_translation + Vec3::new(0.0, 0.55, -2.10);
            let bloom_spin = initial_translation + Vec3::new(2.1, 0.35, -0.55);
            let bloom_finish = initial_translation + Vec3::new(3.0, 0.15, 1.80);
            let bloom_return = initial_translation + Vec3::new(1.0, 0.25, -2.40);

            translation = initial_translation;
            rotation = rot_0;
            scale = scale_1;
            tint = start_color;

            append_demo_phase(
                &mut builder,
                &mut translation,
                bloom_slide,
                0.80,
                &mut rotation,
                rot_30,
                140.0,
                &mut scale,
                bloom_scale,
                0.95,
                &mut tint,
                color_end,
                0.75,
            )?;
            append_demo_phase(
                &mut builder,
                &mut translation,
                bloom_spin,
                0.70,
                &mut rotation,
                rot_120,
                160.0,
                &mut scale,
                scale_078,
                1.05,
                &mut tint,
                start_color,
                0.80,
            )?;
            append_demo_phase(
                &mut builder,
                &mut translation,
                bloom_finish,
                0.65,
                &mut rotation,
                rot_240,
                160.0,
                &mut scale,
                scale_145,
                1.00,
                &mut tint,
                color_end,
                0.80,
            )?;
            append_demo_phase(
                &mut builder,
                &mut translation,
                bloom_return,
                0.80,
                &mut rotation,
                rot_30,
                140.0,
                &mut scale,
                scale_078,
                1.05,
                &mut tint,
                start_color,
                0.75,
            )?;
        }
    }

    builder.build()
}

#[allow(clippy::too_many_arguments)]
fn append_demo_phase(
    builder: &mut PlanBuilder,
    translation: &mut Vec3,
    translation_end: Vec3,
    translation_speed: f32,
    rotation: &mut Quat,
    rotation_end: Quat,
    rotation_speed: f32,
    scale: &mut Vec3,
    scale_end: Vec3,
    scale_speed: f32,
    tint: &mut Color,
    tint_end: Color,
    tint_duration: f32,
) -> Result<(), BehaviorError> {
    builder.begin_phase()?;
    builder.push_behavior(&Translate::new(
        *translation,
        translation_end,
        translation_speed,
    ))?;
    builder.push_behavior(&Rotate::new(*rotation, rotation_end, rotation_speed))?;
    builder.push_behavior(&Scale::new(*scale, scale_end, scale_speed))?;
    builder.push_behavior(&Tint::new(*tint, tint_end, tint_duration))?;
    builder.end_phase()?;

    *translation = translation_end;
    *rotation = rotation_end;
    *scale = scale_end;
    *tint = tint_end;

    Ok(())
}
