use bevy::prelude::*;
use bevy_behaviors::prelude::*;
use bevy_behaviors::{phase, plan};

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
    mut registry: ResMut<BehaviorRegistry>,
) {
    if let Err(error) = setup_scene_impl(&mut commands, &mut meshes, &mut materials, &mut registry)
    {
        panic!("failed to seed behaviors demo: {error}");
    }
}

fn setup_scene_impl(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    registry: &mut BehaviorRegistry,
) -> Result<(), BehaviorError> {
    let translate_id = registry.register::<Translate>()?;
    let rotate_id = registry.register::<Rotate>()?;
    let scale_id = registry.register::<Scale>()?;
    let color_id = registry.register::<Tint>()?;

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
            shadows_enabled: true,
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

    let mut spawned = Vec::with_capacity(cube_configs.len());

    for (name, initial_translation, base_color, primary, plan_kind) in cube_configs {
        let material = materials.add(StandardMaterial {
            base_color,
            perceptual_roughness: 0.28,
            metallic: 0.08,
            reflectance: 0.02,
            ..default()
        });

        let entity = if primary {
            let plan = build_demo_plan(plan_kind, initial_translation, base_color)?;
            let plan = plan.compile(registry)?;
            commands
                .spawn((
                    Name::new(name),
                    DemoCube,
                    PrimaryDemoCube,
                    Mesh3d(cube_mesh.clone()),
                    MeshMaterial3d(material),
                    Transform::from_translation(initial_translation),
                    BehaviorPlan::new(plan),
                ))
                .id()
        } else {
            let plan = build_demo_plan(plan_kind, initial_translation, base_color)?;
            let plan = plan.compile(registry)?;
            commands
                .spawn((
                    Name::new(name),
                    DemoCube,
                    Mesh3d(cube_mesh.clone()),
                    MeshMaterial3d(material),
                    Transform::from_translation(initial_translation),
                    BehaviorPlan::new(plan),
                ))
                .id()
        };

        spawned.push((name, entity, primary, plan_kind));
    }

    println!("registered Translate behavior id {translate_id}");
    println!("registered Rotate behavior id {rotate_id}");
    println!("registered Scale behavior id {scale_id}");
    println!("registered Tint behavior id {color_id}");
    for (name, entity, primary, plan_kind) in spawned {
        let role = if primary { "primary" } else { "instance" };
        println!(
            "spawned {role} cube {name} with {}: {entity:?}",
            plan_kind.label()
        );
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

    let plan = match kind {
        DemoPlanKind::Primary => plan![
            phase![Translate::new(initial_translation, phase_1_end, 0.85)],
            phase![
                Translate::new(phase_1_end, phase_2_end, 0.70),
                Rotate::new(rot_0, rot_120, 120.0),
            ],
            phase![
                Translate::new(phase_2_end, phase_3_end, 0.65),
                Rotate::new(rot_120, rot_240, 150.0),
                Scale::new(scale_1, scale_145, 1.10),
            ],
            phase![
                Translate::new(phase_3_end, phase_4_end, 0.65),
                Rotate::new(rot_240, rot_30, 150.0),
                Scale::new(scale_145, scale_078, 1.00),
                Tint::new(start_color, color_end, 0.80),
            ],
        ]?,
        DemoPlanKind::Sweep => {
            let sweep_mid = initial_translation + Vec3::new(0.9, 0.55, 1.15);
            let sweep_turn = initial_translation + Vec3::new(-1.2, 0.25, 2.10);
            let sweep_finish = initial_translation + Vec3::new(1.7, 0.20, 2.80);

            plan![
                phase![Translate::new(initial_translation, sweep_mid, 1.10)],
                phase![Rotate::new(rot_120, rot_240, 180.0)],
                phase![
                    Translate::new(sweep_mid, sweep_turn, 0.90),
                    Scale::new(scale_1, scale_145, 1.30),
                ],
                phase![
                    Translate::new(sweep_turn, sweep_finish, 0.75),
                    Tint::new(start_color, color_end, 0.90),
                ],
            ]?
        }
        DemoPlanKind::Bloom => {
            let bloom_scale = Vec3::splat(1.45);
            let bloom_slide = initial_translation + Vec3::new(0.0, 0.55, -2.10);
            let bloom_spin = initial_translation + Vec3::new(2.1, 0.35, -0.55);
            let bloom_finish = initial_translation + Vec3::new(3.0, 0.15, 1.80);

            plan![
                phase![Scale::new(scale_1, bloom_scale, 0.95)],
                phase![Tint::new(start_color, color_end, 0.75)],
                phase![
                    Translate::new(initial_translation, bloom_slide, 0.80),
                    Rotate::new(rot_0, rot_30, 140.0),
                ],
                phase![
                    Translate::new(bloom_slide, bloom_spin, 0.70),
                    Rotate::new(rot_30, rot_120, 160.0),
                    Scale::new(bloom_scale, scale_078, 1.05),
                ],
                phase![
                    Translate::new(bloom_spin, bloom_finish, 0.65),
                    Tint::new(color_end, start_color, 0.80),
                ],
            ]?
        }
    };

    Ok(plan)
}
