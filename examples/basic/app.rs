use bevy::prelude::*;
use bevy_behaviors::prelude::*;
use bevy_ecs::schedule::IntoScheduleConfigs;

#[path = "../shared/visual_behaviors.rs"]
mod behaviors;
mod hud;
mod scene;
#[path = "../shared/mod.rs"]
mod shared;
mod util;

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq, SystemSet)]
enum PostSet {
    Sync,
    Track,
    Hud,
}

pub fn run() {
    behaviors::verify_semantic_identities();

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "bevy_behaviors visual demo".into(),
                resolution: (1440, 900).into(),
                resizable: true,
                ..default()
            }),
            ..default()
        }))
        .add_plugins(BehaviorsPlugin)
        .add_plugins(shared::inspector::BehaviorInspectorPlugin)
        .init_resource::<hud::PlanTracker>()
        .configure_sets(PostUpdate, PostSet::Sync.after(BehaviorsSet::Advance))
        .configure_sets(PostUpdate, PostSet::Track.after(PostSet::Sync))
        .configure_sets(PostUpdate, PostSet::Hud.after(PostSet::Track))
        .add_systems(Startup, (scene::setup_scene, hud::setup_hud).chain())
        .add_systems(
            Update,
            (
                behaviors::translate_system,
                behaviors::rotate_system,
                behaviors::scale_system,
                behaviors::tint_system,
            ),
        )
        .add_systems(
            PostUpdate,
            behaviors::sync_tint_materials.in_set(PostSet::Sync),
        )
        .add_systems(PostUpdate, hud::track_plan_events.in_set(PostSet::Track))
        .add_systems(PostUpdate, hud::update_hud.in_set(PostSet::Hud))
        .run();
}
