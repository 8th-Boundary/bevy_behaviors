use bevy_app::App;
use bevy_behaviors::{DecisionQueue, DecisionSchedulingPlugin};
use bevy_ecs::entity::Entity;

#[test]
fn timers_stagger_and_coalesce() {
    let mut app = App::new();
    app.add_plugins(DecisionSchedulingPlugin);
    let entities: Vec<_> = (0..6).map(|_| app.world_mut().spawn_empty().id()).collect();
    {
        let mut queue = app.world_mut().resource_mut::<DecisionQueue>();
        for (index, &entity) in entities.iter().enumerate() {
            queue.schedule_staggered(entity, 6, index as u64);
        }
        queue.schedule_staggered(entities[1], 6, 1);
        assert_eq!(queue.len(), 6);
    }
    for tick in 1..=6 {
        app.update();
        let mut queue = app.world_mut().resource_mut::<DecisionQueue>();
        assert_eq!(queue.pop_ready(), Some(entities[tick % 6]));
        assert_eq!(queue.pop_ready(), None);
    }
    assert!(app.world().resource::<DecisionQueue>().is_empty());
}

#[test]
fn urgent_wake_promotes_without_duplicate_or_old_timer() {
    let mut app = App::new();
    app.add_plugins(DecisionSchedulingPlugin);
    let first = app.world_mut().spawn_empty().id();
    let second = app.world_mut().spawn_empty().id();
    {
        let mut q = app.world_mut().resource_mut::<DecisionQueue>();
        q.schedule_after(first, 2);
        q.wake(first);
        q.wake_urgent(first);
        q.wake_urgent(first);
        q.wake(second);
        assert_eq!(q.pop_urgent(), Some(first));
        assert_eq!(q.pop_ready(), Some(second));
        assert_eq!(q.pop_ready(), None);
    }
    app.update();
    app.update();
    assert_eq!(
        app.world_mut().resource_mut::<DecisionQueue>().pop_ready(),
        None
    );
}

#[test]
fn reschedule_cancel_and_budget_keep_remaining_work() {
    let mut app = App::new();
    app.add_plugins(DecisionSchedulingPlugin);
    let agents: Vec<Entity> = (0..3).map(|_| app.world_mut().spawn_empty().id()).collect();
    {
        let mut q = app.world_mut().resource_mut::<DecisionQueue>();
        q.schedule_after(agents[0], 1);
        q.schedule_after(agents[0], 3);
        q.schedule_after(agents[1], 1);
        q.wake(agents[2]);
        assert!(q.cancel(agents[2]));
        assert!(!q.cancel(agents[2]));
    }
    app.update();
    assert_eq!(
        app.world_mut().resource_mut::<DecisionQueue>().pop_ready(),
        Some(agents[1])
    );
    app.update();
    assert_eq!(
        app.world_mut().resource_mut::<DecisionQueue>().pop_ready(),
        None
    );
    app.update();
    assert_eq!(
        app.world_mut().resource_mut::<DecisionQueue>().pop_ready(),
        Some(agents[0])
    );
}

#[test]
fn timers_survive_wheel_wrap_and_long_delays() {
    let mut app = App::new();
    app.add_plugins(DecisionSchedulingPlugin);
    let soon = app.world_mut().spawn_empty().id();
    let later = app.world_mut().spawn_empty().id();
    {
        let mut q = app.world_mut().resource_mut::<DecisionQueue>();
        q.schedule_after(soon, 256);
        q.schedule_after(later, 513);
    }
    for _ in 0..255 {
        app.update();
    }
    assert_eq!(
        app.world_mut().resource_mut::<DecisionQueue>().pop_ready(),
        None
    );
    app.update();
    assert_eq!(
        app.world_mut().resource_mut::<DecisionQueue>().pop_ready(),
        Some(soon)
    );
    for _ in 0..256 {
        app.update();
    }
    assert_eq!(
        app.world_mut().resource_mut::<DecisionQueue>().pop_ready(),
        None
    );
    app.update();
    assert_eq!(
        app.world_mut().resource_mut::<DecisionQueue>().pop_ready(),
        Some(later)
    );
}

#[test]
fn recycled_and_sparse_entity_ids_remain_distinct() {
    let mut app = App::new();
    app.add_plugins(DecisionSchedulingPlugin);
    let old = app.world_mut().spawn_empty().id();
    let new = Entity::from_index_and_generation(old.index(), old.generation().after_versions(1));
    assert_eq!(old.index(), new.index());
    assert_ne!(old, new);
    let sparse = Entity::from_raw_u32(20_000_000).unwrap();
    let mut q = app.world_mut().resource_mut::<DecisionQueue>();
    q.wake(old);
    q.wake(new);
    q.wake(sparse);
    q.schedule_after(sparse, 500);
    q.compact();
    assert_eq!(q.pop_ready(), Some(old));
    assert_eq!(q.pop_ready(), Some(new));
    assert_eq!(q.pop_ready(), Some(sparse));
    assert!(q.is_empty());
}
