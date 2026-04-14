use bevy::{
    asset::embedded_asset,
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

fn sync_instance_colors(
    color_buffer: Extract<Res<scene::InstanceColorBuffer>>,
    changed_tints: Extract<
        Query<(&MeshTag, &behaviors::Tint), (Changed<behaviors::Tint>, With<scene::DemoCube>)>,
    >,
    buffers: Res<RenderAssets<GpuShaderStorageBuffer>>,
    render_queue: Res<RenderQueue>,
) {
    let Some(buffer) = buffers.get(&color_buffer.handle) else {
        return;
    };

    let bytes_per_color = std::mem::size_of::<[f32; 4]>() as u64;

    for (mesh_tag, tint) in &changed_tints {
        let linear = tint.current.to_linear();
        let color = [linear.red, linear.green, linear.blue, linear.alpha];
        let offset = mesh_tag.0 as u64 * bytes_per_color;
        render_queue.write_buffer(&buffer.buffer, offset, bytemuck::bytes_of(&color));
    }
}

pub(crate) fn run() {
    App::new()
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
                behaviors::translate_system,
                behaviors::rotate_system,
                behaviors::scale_system,
                behaviors::tint_system,
            ),
        )
        .run();
}
