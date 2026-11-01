//! A shared 500k-agent simulation with optional, decoupled visualization.
//! See `docs/agent-view.md` for controls, measurements, and limitations.
use std::{collections::VecDeque, time::Instant};

use bevy::{asset::RenderAssetUsages, prelude::*, window::PresentMode};
use bevy_behaviors::prelude::*;

#[derive(Resource)]
struct Config {
    agents: usize,
    initial_agents: usize,
    resource_nodes: usize,
    faction_colors: [[f32; 4]; 2],
    frames: usize,
    warmup: usize,
    snapshot_every: usize,
    workers: usize,
    speed: f32,
    sim_speed: f32,
    view: usize,
    capture: Option<String>,
    capture_frame: usize,
    headless: bool,
    fixed_step: bool,
}

impl Config {
    fn from_args() -> Self {
        let mut config = Self {
            agents: 500_000,
            initial_agents: 2_000,
            resource_nodes: 64,
            faction_colors: [[0.08, 0.65, 1.0, 1.0], [1.0, 0.25, 0.20, 1.0]],
            frames: 0,
            warmup: 60,
            snapshot_every: 1,
            workers: std::thread::available_parallelism().map_or(4, |n| n.get().min(8)),
            speed: simulation::SPEED,
            sim_speed: 1.0,
            view: 1,
            capture: None,
            capture_frame: 180,
            headless: false,
            fixed_step: false,
        };
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--headless" => config.headless = true,
                "--fixed-step" => config.fixed_step = true,
                "--agents" => config.agents = number(&mut args, "--agents"),
                "--initial-agents" => config.initial_agents = number(&mut args, "--initial-agents"),
                "--resource-nodes" => config.resource_nodes = number(&mut args, "--resource-nodes"),
                "--frames" => config.frames = number(&mut args, "--frames"),
                "--warmup" => config.warmup = number(&mut args, "--warmup"),
                "--snapshot-every" => config.snapshot_every = number(&mut args, "--snapshot-every"),
                "--workers" => config.workers = number(&mut args, "--workers"),
                "--speed" => {
                    config.speed = args
                        .next()
                        .expect("--speed needs a number")
                        .parse()
                        .expect("--speed needs a finite nonnegative number")
                }
                "--sim-speed" => {
                    config.sim_speed = args
                        .next()
                        .expect("--sim-speed needs a number")
                        .parse()
                        .expect("--sim-speed needs a number from 0 to 10");
                }
                "--view" => config.view = number(&mut args, "--view"),
                "--capture" => config.capture = Some(args.next().expect("--capture needs a path")),
                "--capture-frame" => config.capture_frame = number(&mut args, "--capture-frame"),
                "--help" | "-h" => {
                    println!(
                        "agent_view [--headless] [--fixed-step] [--agents CAP] [--initial-agents N] [--resource-nodes 16|32|64] [--frames N] [--warmup N] [--snapshot-every N] [--workers N] [--speed UNITS_PER_SECOND] [--sim-speed 0..10] [--view 1|2|3|4] [--capture PATH]\nVisual mode opens a setup menu unless --frames is specified; headless defaults to 300 frames."
                    );
                    std::process::exit(0);
                }
                _ => panic!("unknown argument: {arg}; use --help"),
            }
        }
        assert!(
            config.agents > 0 && config.agents <= u32::MAX as usize,
            "agents must be between 1 and u32::MAX"
        );
        config.initial_agents = config.initial_agents.min(config.agents);
        assert!(
            config.initial_agents > 0,
            "initial population must be nonzero"
        );
        assert!(
            config.snapshot_every > 0,
            "snapshot interval must be nonzero"
        );
        assert!(config.workers > 0, "worker count must be nonzero");
        assert!(
            [16, 32, 64].contains(&config.resource_nodes),
            "resource nodes must be 16, 32, or 64"
        );
        assert!(
            config.speed.is_finite() && config.speed >= 0.0,
            "speed must be finite and nonnegative"
        );
        assert!(
            config.sim_speed.is_finite() && (0.0..=10.0).contains(&config.sim_speed),
            "simulation speed must be between 0 and 10"
        );
        assert!((1..=4).contains(&config.view), "view must be 1, 2, 3 or 4");
        if config.headless && config.frames == 0 {
            config.frames = 300;
        }
        config
    }
}

fn number(args: &mut impl Iterator<Item = String>, flag: &str) -> usize {
    args.next()
        .unwrap_or_else(|| panic!("{flag} needs a number"))
        .parse()
        .unwrap_or_else(|_| panic!("{flag} needs a nonnegative integer"))
}

#[path = "agent_view/simulation.rs"]
mod simulation;

use simulation::{
    Agent, Coordinators, Faction, GuardAction, Health, Navigation, Resources, Role, RolePlans,
    SpatialGrid, WorkerAction,
};

#[derive(SystemSet, Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Measured {
    Grid,
    Coordinator,
    Sense,
    WorkerDecision,
    Decision,
    Navigation,
    Work,
    Snapshot,
}

#[derive(Resource, Default)]
struct SimulationFrame(usize);

#[derive(Resource)]
struct SimulationSpeed(f32);
impl Default for SimulationSpeed {
    fn default() -> Self {
        Self(1.0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LaunchPhase {
    Menu,
    Starting,
    Running,
}
#[derive(Resource)]
struct Launch(LaunchPhase);
fn simulation_running(launch: Res<Launch>) -> bool {
    launch.0 == LaunchPhase::Running
}
fn simulation_starting(launch: Res<Launch>) -> bool {
    launch.0 == LaunchPhase::Starting
}
fn simulation_menu(launch: Res<Launch>) -> bool {
    launch.0 == LaunchPhase::Menu
}

#[derive(Clone, Copy, Default)]
struct Sample {
    sim_steps: usize,
    activation: f64,
    activation_entities: usize,
    grid: f64,
    coordinator: f64,
    coordinator_entities: usize,
    sense: f64,
    sense_entities: usize,
    guard_entities: usize,
    worker_decision: f64,
    worker_decision_entities: usize,
    decision: f64,
    ai_update: f64,
    navigation: f64,
    work: f64,
    finalize: f64,
    restart: f64,
    snapshot: f64,
    frame: f64,
    completed: usize,
}

#[derive(Resource)]
struct Metrics {
    activation_start: Instant,
    grid_start: Instant,
    coordinator_start: Instant,
    sense_start: Instant,
    worker_decision_start: Instant,
    decision_start: Instant,
    navigation_start: Instant,
    work_start: Instant,
    finalize_start: Instant,
    last_frame: Instant,
    current: Sample,
    samples: VecDeque<Sample>,
    frame: usize,
    rate: FrameRate,
    activities: [usize; 16],
    jobs: [[usize; simulation::JOB_COUNT]; 2],
    moving: usize,
    fleeing: usize,
    population: usize,
    sim_tick_at_rate: usize,
    actual_speed: Option<f64>,
    stages: StageWindow,
}

const STAGE_COUNT: usize = 11;

#[derive(Clone, Copy, Default)]
struct StageAggregate {
    samples: usize,
    min_ms: f64,
    min_entities: usize,
    sum_ms: f64,
    sum_entities: u64,
    max_ms: f64,
    max_entities: usize,
}

impl StageAggregate {
    fn record(&mut self, ms: f64, entities: usize) {
        if self.samples == 0 || ms < self.min_ms {
            self.min_ms = ms;
            self.min_entities = entities;
        }
        if self.samples == 0 || ms > self.max_ms {
            self.max_ms = ms;
            self.max_entities = entities;
        }
        self.sum_ms += ms;
        self.sum_entities += entities as u64;
        self.samples += 1;
    }

    fn line(&self, label: &str, detail: &str) -> String {
        if self.samples == 0 {
            return format!("{label}: measuring...");
        }
        format!(
            "{label}: {:.2} / {:.2} / {:.2} ms | entities {} / {:.0} / {} {detail}",
            self.min_ms,
            self.sum_ms / self.samples as f64,
            self.max_ms,
            self.min_entities,
            self.sum_entities as f64 / self.samples as f64,
            self.max_entities
        )
    }
}

#[derive(Default)]
struct StageWindow {
    current: [StageAggregate; STAGE_COUNT],
    last: Option<[StageAggregate; STAGE_COUNT]>,
}

impl StageWindow {
    fn record(&mut self, sample: Sample, agents: usize) {
        let values = [
            (sample.activation, sample.activation_entities),
            (sample.grid, agents * sample.sim_steps),
            (sample.coordinator, sample.coordinator_entities),
            (sample.sense, sample.sense_entities),
            (sample.worker_decision, sample.worker_decision_entities),
            (sample.decision, sample.guard_entities),
            (sample.navigation, agents * sample.sim_steps),
            (sample.work, agents * sample.sim_steps),
            (sample.finalize, sample.completed),
            (sample.restart, sample.completed),
            (sample.snapshot, agents),
        ];
        for (index, (ms, entities)) in values.into_iter().enumerate() {
            if (index == 10 && ms > 0.0) || (index != 10 && sample.sim_steps > 0) {
                self.current[index].record(ms, entities);
            }
        }
    }

    fn finish(&mut self) {
        self.last = Some(self.current);
        self.current = [StageAggregate::default(); STAGE_COUNT];
    }
}

struct FrameRate {
    start: Instant,
    frames: usize,
    longest: f64,
    last: Option<(f64, f64)>,
}

impl FrameRate {
    fn new(now: Instant) -> Self {
        Self {
            start: now,
            frames: 0,
            longest: 0.0,
            last: None,
        }
    }

    fn record(&mut self, now: Instant, frame_ms: f64) -> bool {
        self.frames += 1;
        self.longest = self.longest.max(frame_ms);
        let elapsed = now.duration_since(self.start).as_secs_f64();
        if elapsed >= 1.0 {
            self.last = Some((self.frames as f64 / elapsed, self.longest));
            self.start = now;
            self.frames = 0;
            self.longest = 0.0;
            return true;
        }
        false
    }
}

impl Default for Metrics {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            activation_start: now,
            grid_start: now,
            coordinator_start: now,
            sense_start: now,
            worker_decision_start: now,
            decision_start: now,
            navigation_start: now,
            work_start: now,
            finalize_start: now,
            last_frame: now,
            current: Sample::default(),
            samples: VecDeque::with_capacity(600),
            frame: 0,
            rate: FrameRate::new(now),
            activities: [0; 16],
            jobs: [[0; simulation::JOB_COUNT]; 2],
            moving: 0,
            fleeing: 0,
            population: 0,
            sim_tick_at_rate: 0,
            actual_speed: None,
            stages: StageWindow::default(),
        }
    }
}

fn millis(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1_000.0
}
fn reset_frame_sample(mut metrics: ResMut<Metrics>) {
    metrics.current = Sample::default();
}
fn begin_sim_step(mut frame: ResMut<SimulationFrame>, mut metrics: ResMut<Metrics>) {
    frame.0 = frame.0.saturating_add(1);
    metrics.current.sim_steps += 1;
}
fn activation_start(mut metrics: ResMut<Metrics>, queue: Res<PlanWorkQueue>) {
    metrics.activation_start = Instant::now();
    metrics.current.activation_entities += queue.len();
}
fn activation_end(mut metrics: ResMut<Metrics>) {
    metrics.current.activation += millis(metrics.activation_start);
}
fn grid_start(mut metrics: ResMut<Metrics>) {
    metrics.grid_start = Instant::now();
}
fn grid_end(mut metrics: ResMut<Metrics>) {
    metrics.current.grid += millis(metrics.grid_start);
}
fn coordinator_start(mut metrics: ResMut<Metrics>, frame: Res<SimulationFrame>) {
    metrics.coordinator_start = Instant::now();
    metrics.current.coordinator_entities += if frame.0.is_multiple_of(60) { 2 } else { 0 };
}
fn coordinator_end(mut metrics: ResMut<Metrics>) {
    metrics.current.coordinator += millis(metrics.coordinator_start);
}
fn sense_start(
    mut metrics: ResMut<Metrics>,
    guards: Query<(), With<GuardAction>>,
    workers: Query<(), With<WorkerAction>>,
) {
    metrics.sense_start = Instant::now();
    metrics.current.guard_entities += guards.iter().len();
    metrics.current.sense_entities += guards.iter().len() + workers.iter().len();
}
fn sense_end(mut metrics: ResMut<Metrics>) {
    metrics.current.sense += millis(metrics.sense_start);
}
fn worker_decision_start(mut metrics: ResMut<Metrics>, workers: Query<(), With<WorkerAction>>) {
    metrics.worker_decision_start = Instant::now();
    metrics.current.worker_decision_entities += workers.iter().len();
}
fn worker_decision_end(mut metrics: ResMut<Metrics>) {
    metrics.current.worker_decision += millis(metrics.worker_decision_start);
}
fn decision_start(mut metrics: ResMut<Metrics>) {
    metrics.decision_start = Instant::now();
}
fn decision_end(mut metrics: ResMut<Metrics>) {
    metrics.current.decision += millis(metrics.decision_start);
}
fn navigation_start(mut metrics: ResMut<Metrics>) {
    metrics.navigation_start = Instant::now();
}
fn navigation_end(mut metrics: ResMut<Metrics>) {
    metrics.current.navigation += millis(metrics.navigation_start);
}
fn work_start(mut metrics: ResMut<Metrics>) {
    metrics.work_start = Instant::now();
}
fn work_end(mut metrics: ResMut<Metrics>) {
    metrics.current.work += millis(metrics.work_start);
    metrics.current.ai_update += millis(metrics.grid_start);
}
fn finalize_start(mut metrics: ResMut<Metrics>) {
    metrics.finalize_start = Instant::now();
}
fn finalize_end(mut metrics: ResMut<Metrics>) {
    metrics.current.finalize += millis(metrics.finalize_start);
}

fn restart(
    mut commands: Commands,
    mut completed: ResMut<PlanCompletionQueue>,
    mut plans: Query<(&mut Plan, &mut Agent, &mut Health)>,
    mut work: ResMut<PlanWorkQueue>,
    mut metrics: ResMut<Metrics>,
    coordinators: Res<Coordinators>,
    resources: Res<Resources>,
    templates: Res<RolePlans>,
) {
    let started = Instant::now();
    let mut count = 0;
    for entity in completed.drain() {
        if let Ok((mut plan, mut agent, mut health)) = plans.get_mut(entity) {
            plan.reset_runtime()
                .expect("completed plan must be terminal");
            let policy = &coordinators.0[agent.faction.index()];
            if let Some(role) =
                simulation::reassign_finished(&mut agent, &mut health, &resources, policy)
            {
                simulation::change_role_behavior(
                    &mut commands,
                    entity,
                    &mut plan,
                    &templates,
                    role,
                );
            }
            work.enqueue(entity);
            count += 1;
        }
    }
    metrics.current.restart += millis(started);
    metrics.current.completed += count;
}

fn report(
    mut metrics: ResMut<Metrics>,
    config: Res<Config>,
    simulation: Res<SimulationFrame>,
    agents: Query<&Agent>,
    mut exit: MessageWriter<AppExit>,
) {
    metrics.frame += 1;
    let now = Instant::now();
    metrics.current.frame = now.duration_since(metrics.last_frame).as_secs_f64() * 1_000.0;
    metrics.last_frame = now;
    if metrics.frame == 1 {
        metrics.rate = FrameRate::new(now);
        metrics.sim_tick_at_rate = simulation.0;
    } else {
        let frame_ms = metrics.current.frame;
        let sample = metrics.current;
        metrics.stages.record(sample, agents.iter().len());
        let elapsed = now.duration_since(metrics.rate.start).as_secs_f64();
        if metrics.rate.record(now, frame_ms) {
            metrics.stages.finish();
            metrics.actual_speed =
                Some(simulation.0.saturating_sub(metrics.sim_tick_at_rate) as f64 / 60.0 / elapsed);
            metrics.sim_tick_at_rate = simulation.0;
        }
    }
    if metrics.frame > config.warmup {
        if metrics.samples.len() == 600 {
            metrics.samples.pop_front();
        }
        let current = metrics.current;
        metrics.samples.push_back(current);
    }
    if (metrics.frame.is_multiple_of(60) || (config.frames != 0 && metrics.frame == config.frames))
        && !metrics.samples.is_empty()
    {
        let (behavior, p95) = percentile(&metrics.samples, |s| {
            s.activation + s.ai_update + s.finalize + s.restart
        });
        let refreshes: VecDeque<_> = metrics
            .samples
            .iter()
            .copied()
            .filter(|sample| sample.snapshot > 0.0)
            .collect();
        let (grid_median, grid_p95) = percentile(&metrics.samples, |s| s.grid);
        let snapshot = if refreshes.is_empty() {
            "n/a".to_string()
        } else {
            let (median, p95) = percentile(&refreshes, |s| s.snapshot);
            format!("{median:.3} p95={p95:.3}")
        };
        let (frame, frame_p95) = percentile(&metrics.samples, |s| s.frame);
        let (frame_p99, frame_max) = tail(&metrics.samples, |s| s.frame);
        let rate = metrics.rate.last.map_or_else(
            || "warming up".to_string(),
            |(fps, worst)| format!("{fps:.1} FPS, longest {worst:.2} ms"),
        );
        println!(
            "frame={} sim_tick={} sim_steps={} agents={} completed={} {rate} behavior_ms median={behavior:.3} p95={p95:.3} [activation={:.3} grid={:.3} searches={:.3} decisions={:.3} navigation={:.3} actions={:.3} finalize={:.3} restart={:.3} last frame] grid_ms median={grid_median:.3} p95={grid_p95:.3} snapshot_ms_per_refresh median={snapshot} frame_wall_ms median={frame:.3} p95={frame_p95:.3} p99={frame_p99:.3} max={frame_max:.3}",
            metrics.frame,
            simulation.0,
            metrics.current.sim_steps,
            agents.iter().len(),
            metrics.current.completed,
            metrics.current.activation,
            metrics.current.grid,
            metrics.current.sense,
            metrics.current.decision,
            metrics.current.navigation,
            metrics.current.work,
            metrics.current.finalize,
            metrics.current.restart
        );
    }
    if config.frames != 0 && metrics.frame >= config.frames {
        exit.write(AppExit::Success);
    }
}

fn percentile(samples: &VecDeque<Sample>, get: impl Fn(&Sample) -> f64) -> (f64, f64) {
    let mut values: Vec<_> = samples.iter().map(get).collect();
    values.sort_by(f64::total_cmp);
    let index = |q: f64| {
        ((values.len() as f64 * q).ceil() as usize)
            .saturating_sub(1)
            .min(values.len() - 1)
    };
    (values[index(0.5)], values[index(0.95)])
}
fn tail(samples: &VecDeque<Sample>, get: impl Fn(&Sample) -> f64) -> (f64, f64) {
    let mut values: Vec<_> = samples.iter().map(get).collect();
    values.sort_by(f64::total_cmp);
    let index = ((values.len() as f64 * 0.99).ceil() as usize)
        .saturating_sub(1)
        .min(values.len() - 1);
    (values[index], *values.last().unwrap())
}

#[path = "agent_view/scene.rs"]
mod scene;

fn main() {
    let config = Config::from_args();
    let headless = config.headless;
    let fixed_step = config.fixed_step;
    let frames = config.frames;
    let initial_sim_speed = config.sim_speed;
    let show_menu = !headless && frames == 0;
    println!(
        "agents={} factions=2 behavior_types=2 width=1 workers={} speed={} headless={} snapshot_every={} warmup={} frames={} (0 means until closed)",
        config.agents,
        config.workers,
        config.speed,
        headless,
        config.snapshot_every,
        config.warmup,
        frames
    );
    bevy_tasks::ComputeTaskPool::get_or_init(|| {
        bevy_tasks::TaskPoolBuilder::new()
            .num_threads(config.workers)
            .build()
    });
    let mut app = App::new();
    if headless {
        app.add_plugins(MinimalPlugins);
    } else {
        app.add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: format!("Behavior simulation ({})", std::process::id()),
                resolution: (1280, 900).into(),
                present_mode: PresentMode::AutoNoVsync,
                ..default()
            }),
            ..default()
        }));
    }
    if headless || fixed_step {
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f64(1.0 / 60.0),
        ));
    }
    app.insert_resource(config)
        .insert_resource(Launch(if show_menu {
            LaunchPhase::Menu
        } else {
            LaunchPhase::Running
        }))
        .init_resource::<Metrics>()
        .init_resource::<SimulationFrame>()
        .insert_resource(SimulationSpeed(initial_sim_speed))
        .insert_resource(Time::<Fixed>::from_hz(60.0))
        .insert_resource(BehaviorSchedules::new(FixedPreUpdate, FixedPostUpdate))
        .init_resource::<Resources>()
        .init_resource::<Coordinators>()
        .init_resource::<RolePlans>()
        .init_resource::<simulation::Recruitment>()
        .init_resource::<SpatialGrid>()
        .init_resource::<Navigation>()
        .add_plugins(BehaviorsPlugin)
        .register_behavior_lifecycle::<WorkerAction>()
        .register_behavior_lifecycle::<GuardAction>()
        .register_behavior_transitions::<WorkerAction>()
        .register_behavior_transitions::<GuardAction>()
        .add_systems(PreUpdate, reset_frame_sample.run_if(simulation_running))
        .add_systems(
            FixedPreUpdate,
            (
                begin_sim_step.before(BehaviorsSet::Activate),
                activation_start.before(BehaviorsSet::Activate),
                activation_end.after(BehaviorsSet::Activate),
            )
                .run_if(simulation_running),
        )
        .add_systems(
            FixedUpdate,
            (
                grid_start.before(Measured::Grid),
                simulation::rebuild_grid.in_set(Measured::Grid),
                grid_end.after(Measured::Grid).before(Measured::Coordinator),
                coordinator_start
                    .after(grid_end)
                    .before(Measured::Coordinator),
                simulation::coordinate_factions.in_set(Measured::Coordinator),
                coordinator_end
                    .after(Measured::Coordinator)
                    .before(Measured::Sense)
                    .before(Measured::WorkerDecision),
                sense_start.after(coordinator_end).before(Measured::Sense),
                (
                    worker_decision_start
                        .after(coordinator_end)
                        .after(simulation::sense_workers)
                        .before(Measured::WorkerDecision),
                    simulation::decide_workers.in_set(Measured::WorkerDecision),
                    worker_decision_end
                        .after(Measured::WorkerDecision)
                        .before(Measured::Navigation),
                ),
                (simulation::sense_guards, simulation::sense_workers).in_set(Measured::Sense),
                sense_end.after(Measured::Sense).before(Measured::Decision),
                decision_start.after(sense_end).before(Measured::Decision),
                simulation::decide_guards.in_set(Measured::Decision),
                decision_end
                    .after(Measured::Decision)
                    .before(Measured::Navigation),
                navigation_start
                    .after(decision_end)
                    .after(worker_decision_end)
                    .before(Measured::Navigation),
                (
                    simulation::refresh_navigation,
                    simulation::route.after(simulation::refresh_navigation),
                )
                    .in_set(Measured::Navigation),
                navigation_end
                    .after(Measured::Navigation)
                    .before(Measured::Work),
                work_start.after(navigation_end).before(Measured::Work),
                (simulation::execute_workers, simulation::execute_guards).in_set(Measured::Work),
                work_end.after(Measured::Work),
                simulation::recruit.after(work_end),
            )
                .run_if(simulation_running),
        )
        .add_systems(
            FixedPostUpdate,
            (
                finalize_start.before(BehaviorsSet::Finalize),
                finalize_end.after(BehaviorsSet::Advance),
                restart.after(finalize_end),
            )
                .run_if(simulation_running),
        );
    app.world_mut()
        .resource_mut::<Time<Virtual>>()
        .set_relative_speed(initial_sim_speed);
    app.add_systems(PostUpdate, report.run_if(simulation_running));
    if !show_menu {
        app.add_systems(
            Startup,
            (
                simulation::configure_resources,
                simulation::seed,
                simulation::init_housing,
            )
                .chain(),
        );
    }
    if !headless {
        app.init_resource::<scene::PanelState>();
        app.init_resource::<scene::FactionViews>();
        app.add_plugins((
            bevy::camera_controller::free_camera::FreeCameraPlugin,
            scene::AgentRenderPlugin,
        ));
        if show_menu {
            app.add_systems(Startup, scene::setup_menu);
            app.add_systems(
                Update,
                (
                    scene::menu_controls.run_if(simulation_menu),
                    (
                        simulation::configure_resources,
                        simulation::seed,
                        simulation::init_housing,
                        scene::setup_view,
                        scene::finish_menu,
                    )
                        .chain()
                        .run_if(simulation_starting),
                )
                    .chain(),
            );
        } else {
            app.add_systems(Startup, scene::setup_view.after(simulation::init_housing));
        }
        app.add_systems(
            Update,
            (
                scene::snapshot.in_set(Measured::Snapshot),
                scene::speed_controls.before(Measured::Snapshot),
                scene::sync_building_visuals,
                scene::panel_controls
                    .after(Measured::Snapshot)
                    .before(scene::update_hud),
                scene::faction_panel_controls.after(scene::panel_controls),
                scene::update_faction_panels.after(Measured::Snapshot),
                scene::update_hud.after(Measured::Snapshot),
                scene::camera_shortcuts
                    .after(bevy::camera_controller::free_camera::run_freecamera_controller),
                scene::capture,
            )
                .run_if(simulation_running),
        );
        app.run();
    } else {
        app.finish();
        app.cleanup();
        for _ in 0..frames {
            app.update();
        }
        let mut query = app.world_mut().query::<&Plan>();
        let count = query.iter(app.world()).count();
        let errors = app.world().resource::<PlanErrorQueue>().len();
        let mut query =
            app.world_mut()
                .query::<(&Agent, &Health, Option<&WorkerAction>, Option<&GuardAction>)>();
        let mut roles = [0_usize; 4];
        let mut worker_carrying = 0_u64;
        let mut moving = 0_usize;
        let mut dead = 0_usize;
        let mut jobs = [[0_usize; simulation::JOB_COUNT]; 2];
        let mut raids_out = 0_usize;
        let mut raids_returning = 0_usize;
        let mut transports_en_route = 0_usize;
        let mut crowd_blocked = 0_usize;
        let mut obstacle_blocked = 0_usize;
        for (agent, health, worker, guard) in query.iter(app.world()) {
            let role = agent.role;
            let index = agent.faction.index() * 2 + usize::from(role == Role::Guard);
            assert_eq!(
                usize::from(worker.is_some()) + usize::from(guard.is_some()),
                1
            );
            assert_eq!(worker.is_some(), role == Role::Worker);
            assert_eq!((agent.job as usize) < 7, role == Role::Worker);
            assert!(agent.position.is_finite());
            roles[index] += 1;
            moving += usize::from(agent.moved && health.fraction() > 0.0);
            crowd_blocked += usize::from(agent.crowd_budget <= 0.001 && health.fraction() > 0.0);
            obstacle_blocked +=
                usize::from(agent.movement_limit <= 0.001 && health.fraction() > 0.0);
            dead += usize::from(health.fraction() == 0.0);
            if health.fraction() > 0.0 {
                jobs[agent.faction.index()][agent.job as usize] += 1;
                raids_out += usize::from(agent.stage == simulation::GUARD_RAID);
                raids_returning += usize::from(agent.stage == simulation::GUARD_RAID_RETURN);
                transports_en_route += usize::from(
                    agent.job == simulation::Job::Transport
                        && agent.stage == simulation::WORKER_RETURN,
                );
            }
            if role == Role::Worker && agent.carrying && agent.cargo_source.is_none() {
                worker_carrying += 1;
            }
        }
        let resources = app.world().resource::<Resources>();
        let delivered = resources
            .delivered
            .load(std::sync::atomic::Ordering::Relaxed);
        let remaining = resources.remaining();
        let deaths = resources.deaths.load(std::sync::atomic::Ordering::Relaxed);
        let respawns = resources
            .respawns
            .load(std::sync::atomic::Ordering::Relaxed);
        let hits = resources.hits.load(std::sync::atomic::Ordering::Relaxed);
        assert_eq!(
            resources.initial_total() + resources.grown.load(std::sync::atomic::Ordering::Relaxed),
            remaining + delivered + worker_carrying,
            "resource accounting mismatch"
        );
        let config = app.world().resource::<Config>();
        let births = resources
            .births
            .iter()
            .map(|n| n.load(std::sync::atomic::Ordering::Relaxed) as usize)
            .sum::<usize>();
        assert_eq!(count, config.initial_agents.min(config.agents) + births);
        assert!(count <= config.agents);
        assert_eq!(
            deaths,
            respawns + dead as u64,
            "health and respawn accounting mismatch"
        );
        assert_eq!(errors, 0, "simulation reported plan errors");
        println!("crowd_blocked={crowd_blocked} obstacle_blocked={obstacle_blocked}");
        println!(
            "verified_agents={count} blue_workers={} blue_guards={} red_workers={} red_guards={} moving={moving} dead={dead} hits={hits} deaths={deaths} respawns={respawns} delivered={delivered} remaining={remaining} workers_carrying={worker_carrying} plan_errors={errors}",
            roles[0], roles[1], roles[2], roles[3]
        );
        println!(
            "jobs_wood_food_stone_haul_refine_build_plant_guard_recon_raid blue={:?} red={:?} refined={} built={} repaired={} shipped={} plundered_blue={} plundered_red={} blocked_spawn_attempts={} role_changes_blue={} role_changes_red={} raids_out={raids_out} raids_returning={raids_returning} transports_en_route={transports_en_route}",
            jobs[0],
            jobs[1],
            resources.refined.load(std::sync::atomic::Ordering::Relaxed),
            resources.built.load(std::sync::atomic::Ordering::Relaxed),
            resources
                .repaired
                .load(std::sync::atomic::Ordering::Relaxed),
            resources
                .shipped_resources
                .load(std::sync::atomic::Ordering::Relaxed),
            resources.plundered[0].load(std::sync::atomic::Ordering::Relaxed),
            resources.plundered[1].load(std::sync::atomic::Ordering::Relaxed),
            resources
                .spawn_blocked
                .load(std::sync::atomic::Ordering::Relaxed),
            resources.role_changes[0].load(std::sync::atomic::Ordering::Relaxed),
            resources.role_changes[1].load(std::sync::atomic::Ordering::Relaxed)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{tail, FrameRate, Sample, StageAggregate, StageWindow};
    use bevy::prelude::*;
    use std::collections::VecDeque;
    use std::time::{Duration, Instant};

    #[derive(Resource, Default)]
    struct FixedTicks(usize);

    #[test]
    fn virtual_speed_pauses_and_runs_ten_fixed_steps_per_frame() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::from_secs_f64(1.0 / 60.0),
            ))
            .insert_resource(Time::<Fixed>::from_hz(60.0))
            .init_resource::<FixedTicks>()
            .add_systems(FixedUpdate, |mut ticks: ResMut<FixedTicks>| ticks.0 += 1);
        app.update();
        for _ in 0..6 {
            app.update();
        }
        let at_one = app.world().resource::<FixedTicks>().0;
        assert!((5..=6).contains(&at_one));
        app.world_mut()
            .resource_mut::<Time<Virtual>>()
            .set_relative_speed(0.0);
        for _ in 0..6 {
            app.update();
        }
        assert_eq!(app.world().resource::<FixedTicks>().0, at_one);
        app.world_mut()
            .resource_mut::<Time<Virtual>>()
            .set_relative_speed(10.0);
        for _ in 0..6 {
            app.update();
        }
        let fast = app.world().resource::<FixedTicks>().0 - at_one;
        assert!(
            (59..=61).contains(&fast),
            "ten times speed ran {fast} fixed ticks"
        );
    }

    #[test]
    fn rate_reports_each_completed_window_and_resets_the_maximum() {
        let start = Instant::now();
        let mut rate = FrameRate::new(start);
        for (elapsed, frame_ms) in [(10, 10.0), (60, 50.0), (180, 120.0), (1000, 820.0)] {
            rate.record(start + Duration::from_millis(elapsed), frame_ms);
        }
        assert_eq!(rate.last, Some((4.0, 820.0)));
        assert_eq!(rate.frames, 0);
        for elapsed in [1250, 1500, 1750, 2000] {
            rate.record(start + Duration::from_millis(elapsed), 250.0);
        }
        assert_eq!(rate.last, Some((4.0, 250.0)));
    }

    #[test]
    fn timing_extremes_keep_their_matching_entity_counts() {
        let mut aggregate = StageAggregate::default();
        aggregate.record(3.0, 10);
        aggregate.record(1.0, 15);
        aggregate.record(5.0, 8);
        assert_eq!((aggregate.min_ms, aggregate.min_entities), (1.0, 15));
        assert_eq!((aggregate.max_ms, aggregate.max_entities), (5.0, 8));
        assert_eq!(aggregate.sum_ms / aggregate.samples as f64, 3.0);
        assert_eq!(aggregate.sum_entities, 33);
    }

    #[test]
    fn skipped_snapshots_do_not_count_as_zero_duration_samples() {
        let mut window = StageWindow::default();
        window.record(Sample::default(), 9);
        window.record(
            Sample {
                snapshot: 2.0,
                ..Sample::default()
            },
            9,
        );
        window.finish();
        let snapshot = window.last.unwrap()[10];
        assert_eq!(snapshot.samples, 1);
        assert_eq!((snapshot.min_ms, snapshot.min_entities), (2.0, 9));
    }

    #[test]
    fn frame_tail_reports_p99_and_max_after_warmup() {
        let samples: VecDeque<_> = (1..=100)
            .map(|frame| Sample {
                frame: frame as f64,
                ..Sample::default()
            })
            .collect();
        assert_eq!(tail(&samples, |sample| sample.frame), (99.0, 100.0));
    }
}
