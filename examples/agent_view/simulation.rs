//! Rule-based multi-agent simulation. The spatial index is rebuilt each update.
#![allow(clippy::type_complexity)] // Disjoint Bevy queries permit concurrent role systems.
use super::*;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
mod navigation;
pub(super) use navigation::{refresh_navigation, route, Navigation};

pub(super) const WORLD_HALF: f32 = 480.0;
// Shared by rendering and navigation; coordinates are in the X/Z ground plane.
pub(super) const LAKES: [(Vec2, Vec2); 3] = [
    (Vec2::new(-30.0, -445.0), Vec2::new(30.0, -345.0)),
    (Vec2::new(-30.0, 345.0), Vec2::new(30.0, 445.0)),
    (Vec2::new(-25.0, -32.0), Vec2::new(25.0, 32.0)),
];
const CELLS: usize = 128;
const CELL_WIDTH: f32 = WORLD_HALF * 2.0 / CELLS as f32;
const DECISION_INTERVAL: usize = 6;
const NODE_SIDE: usize = 8;
const NODE_CAPACITY: u32 = 10_000;
const NODE_REACH: f32 = 3.0;
const THREAT_RADIUS: f32 = 0.9;
const NOTICE_RADIUS: f32 = 3.5;
// World units per second; the former per-update step was about 33 units/sec at 60 Hz.
pub(super) const SPEED: f32 = 4.0;

// The markers identify the centers of broad spawn regions, not single points:
// spreading births out prevents hundreds of thousands of agents overlapping.
pub(super) const SPAWNS: [[[Vec2; 2]; 2]; 2] = [
    [
        [Vec2::new(-175.0, -120.0), Vec2::new(-175.0, 120.0)],
        [Vec2::new(-145.0, -120.0), Vec2::new(-145.0, 120.0)],
    ],
    [
        [Vec2::new(175.0, -120.0), Vec2::new(175.0, 120.0)],
        [Vec2::new(145.0, -120.0), Vec2::new(145.0, 120.0)],
    ],
];

pub(super) const WORKER_SEEK: u8 = 0;
pub(super) const WORKER_TRAVEL: u8 = 1;
pub(super) const WORKER_GATHER: u8 = 2;
pub(super) const WORKER_RETURN: u8 = 3;
pub(super) const GUARD_PATROL: u8 = 4;
pub(super) const GUARD_INVESTIGATE: u8 = 5;
pub(super) const GUARD_CHASE: u8 = 6;
pub(super) const WORKER_REFINE_TRAVEL: u8 = 7;
pub(super) const WORKER_REFINE: u8 = 8;
pub(super) const GUARD_RAID: u8 = 9;
pub(super) const GUARD_RAID_RETURN: u8 = 10;
pub(super) const DEAD: u8 = 11;
pub(super) const WORKER_PLANT_TRAVEL: u8 = 12;
pub(super) const WORKER_PLANT: u8 = 13;
pub(super) const WORKER_BUILD_TRAVEL: u8 = 14;
pub(super) const WORKER_BUILD: u8 = 15;

pub(super) const WOOD: usize = 0;
pub(super) const FOOD: usize = 1;
pub(super) const STONE: usize = 2;
const LUMBER: usize = 3;
const RATIONS: usize = 4;
const BRICKS: usize = 5;
pub(super) const METAL_ORE: usize = 6;
const RESOURCE_COUNT: usize = 7;
pub(super) const FORT: usize = 0;
pub(super) const HOME: usize = 1;
pub(super) const BARRACKS: usize = 2;
pub(super) const REFINERY: usize = 3;
const BUILDING_COUNT: usize = 4;
const BUILD_WOOD: u64 = 20;
const BUILD_STONE: u64 = 10;
const FOOD_SHIPMENT: u64 = 20;
const HOME_CAPACITY: u64 = 128;
const BARRACKS_CAPACITY: u64 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Role {
    Worker,
    Guard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Job {
    Woodcutter,
    Farmer,
    Miner,
    Transport,
    Refiner,
    Builder,
    Forester,
    Guard,
    Recon,
    Raider,
}
pub(super) const JOB_COUNT: usize = 10;
impl Job {
    fn harvest_kind(self) -> Option<usize> {
        match self {
            Self::Woodcutter => Some(WOOD),
            Self::Farmer => Some(FOOD),
            Self::Miner => Some(STONE),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Faction {
    Blue,
    Red,
}
impl Faction {
    pub fn index(self) -> usize {
        match self {
            Self::Blue => 0,
            Self::Red => 1,
        }
    }
    fn enemy(self) -> Self {
        match self {
            Self::Blue => Self::Red,
            Self::Red => Self::Blue,
        }
    }
    pub(super) fn depot_indices(self) -> [usize; 2] {
        match self {
            Self::Blue => [0, 2],
            Self::Red => [1, 3],
        }
    }
}
pub(super) fn faction_for(id: u32) -> Faction {
    if id % 20 < 10 {
        Faction::Blue
    } else {
        Faction::Red
    }
}
pub(super) fn role_for(id: u32) -> Role {
    if id % 10 < 8 {
        Role::Worker
    } else {
        Role::Guard
    }
}
// [blue workers, blue guards, red workers, red guards]
#[cfg(test)]
pub(super) fn population_counts(count: usize) -> [usize; 4] {
    let groups = count / 20;
    let rest = count % 20;
    [
        groups * 8 + rest.min(8),
        groups * 2 + rest.saturating_sub(8).min(2),
        groups * 8 + rest.saturating_sub(10).min(8),
        groups * 2 + rest.saturating_sub(18).min(2),
    ]
}

#[derive(Clone, Copy)]
pub(super) struct FactionPolicy {
    priority: usize,
    raid_target: Vec2,
    pub hostile: bool,
    ration_shortage: bool,
    raid_share: u32,
    recon_share: u32,
    military_share: u32,
}
impl FactionPolicy {
    pub fn priority_name(&self) -> &'static str {
        match self.priority {
            FOOD => "food",
            WOOD => "wood",
            _ => "stone",
        }
    }
}
#[derive(Resource)]
pub(super) struct Coordinators(pub [FactionPolicy; 2]);
impl Default for Coordinators {
    fn default() -> Self {
        Self([
            FactionPolicy {
                priority: WOOD,
                raid_target: Vec2::ZERO,
                hostile: false,
                ration_shortage: false,
                raid_share: 0,
                recon_share: 30,
                military_share: 20,
            },
            FactionPolicy {
                priority: WOOD,
                raid_target: Vec2::ZERO,
                hostile: false,
                ration_shortage: false,
                raid_share: 0,
                recon_share: 30,
                military_share: 20,
            },
        ])
    }
}
pub(super) fn coordinate_factions(
    resources: Res<Resources>,
    frame: Res<SimulationFrame>,
    mut coordinators: ResMut<Coordinators>,
) {
    if !frame.0.is_multiple_of(60) {
        return;
    }
    for faction in [Faction::Blue, Faction::Red] {
        let stock = resources.stocks(faction);
        let population: u64 = faction
            .depot_indices()
            .into_iter()
            .map(|i| {
                resources.depots[i]
                    .occupied
                    .iter()
                    .map(|n| n.load(Ordering::Relaxed))
                    .sum::<u64>()
            })
            .sum();
        let ration_shortage = stock[RATIONS] < population.saturating_mul(2) + 300;
        let priority = if ration_shortage || stock[FOOD] < population / 2 + 200 {
            FOOD
        } else if stock[WOOD] < population / 2 + 200 {
            WOOD
        } else if stock[STONE] < population / 4 + 100 {
            STONE
        } else {
            FOOD
        };
        let intel = resources.recon_target(faction, frame.0 as u64);
        let hostile = intel.is_some();
        coordinators.0[faction.index()] = FactionPolicy {
            priority,
            raid_target: intel.unwrap_or(Vec2::ZERO),
            hostile,
            ration_shortage,
            raid_share: if hostile {
                if ration_shortage {
                    10
                } else {
                    30
                }
            } else {
                0
            },
            recon_share: if intel.is_some() { 15 } else { 30 },
            military_share: if ration_shortage {
                10
            } else if hostile {
                30
            } else {
                20
            },
        };
    }
}

// Shared atomic health permits independent behavior systems to apply damage
// concurrently. The example reads the value directly, not via Changed<Health>.
#[derive(Component)]
pub(super) struct Health {
    current: AtomicU32,
    max: u32,
}

impl Health {
    pub(super) fn new(role: Role) -> Self {
        let max = if role == Role::Guard { 180 } else { 100 };
        Self {
            current: AtomicU32::new(max),
            max,
        }
    }
    fn alive(&self) -> bool {
        self.current.load(Ordering::Relaxed) > 0
    }
    pub fn fraction(&self) -> f32 {
        self.current.load(Ordering::Relaxed) as f32 / self.max as f32
    }
    fn damage(&self, amount: u32) -> Option<bool> {
        self.current
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |health| {
                (health > 0).then_some(health.saturating_sub(amount))
            })
            .ok()
            .map(|previous| previous <= amount)
    }
}

#[derive(Component)]
pub(super) struct Agent {
    pub id: u32,
    pub faction: Faction,
    pub role: Role,
    pub job: Job,
    pub position: Vec2,
    pub home: Vec2,
    pub target: Vec2,
    pub heading: f32,
    pub stage: u8,
    pub carrying: bool,
    pub timer: u16,
    pub node: usize,
    pub cycle: u32,
    pub focus: Vec2,
    pub moved: bool,
    personal_target: Vec2,
    personal_until: usize,
    pub personal_active: bool,
    pub(super) movement_limit: f32,
    pub(super) crowd_budget: f32,
    waypoint: Option<Vec2>,
    nav_from: usize,
    nav_goal: usize,
    nav_direct: bool,
    heading_update: bool,
    avoidance: Vec2,
    attack_cooldown: f32,
    pub attack_flash: f32,
    respawn_remaining: f32,
    pub death_age: f32,
    feed_remaining: f32,
    pub cargo_source: Option<usize>,
    delivery_depot: usize,
    cargo_kind: usize,
    cargo_amount: u64,
    building_kind: usize,
    repairing: bool,
    spawn_depot: usize,
    housed: bool,
}

#[derive(Component, Default)]
pub(super) struct Perception {
    threat: Option<Target>,
    sighting: Option<Vec2>,
    defense: Option<Vec2>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Target {
    entity: Entity,
    position: Vec2,
}

fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846ca68b);
    x ^ (x >> 16)
}

fn random01(x: u32) -> f32 {
    (hash(x) & 0x00ff_ffff) as f32 / 16_777_215.0
}

// Independent service points distribute workers around a depot or resource
// instead of sending everybody to one unreachable point inside its geometry.
fn service_point(center: Vec2, agent: &Agent, inner: f32, outer: f32) -> Vec2 {
    let seed = agent
        .id
        .wrapping_mul(7919)
        .wrapping_add(agent.cycle.wrapping_mul(104729));
    let angle = random01(seed) * std::f32::consts::TAU;
    let radius = inner + (outer - inner) * random01(seed.wrapping_add(971));
    (center + Vec2::new(angle.cos(), angle.sin()) * radius)
        .clamp(Vec2::splat(-WORLD_HALF), Vec2::splat(WORLD_HALF))
}

fn depot_service_point(depot: usize, agent: &Agent) -> Vec2 {
    service_point(DEPOTS[depot], agent, 16.0, 24.0)
}

impl Agent {
    pub(super) fn new(id: u32, role: Role) -> Self {
        let faction = faction_for(id);
        let rank = (id / 20) * 10 + id % 10;
        let depot = faction.depot_indices()[(rank % 2) as usize];
        let slot = rank / 2;
        let angle = slot as f32 * 2.399_963_1;
        let radius = 8.0 + (slot as f32).sqrt() * 0.4;
        let mut position = DEPOTS[depot] + Vec2::new(angle.cos(), angle.sin()) * radius;
        // The central strip starts unoccupied by either faction.
        position.x = if faction == Faction::Blue {
            position.x.min(-18.0)
        } else {
            position.x.max(18.0)
        };
        for (min, max) in LAKES {
            if position.x > min.x - 0.5
                && position.x < max.x + 0.5
                && position.y > min.y - 0.5
                && position.y < max.y + 0.5
            {
                position.x = if faction == Faction::Blue {
                    min.x - 0.5
                } else {
                    max.x + 0.5
                };
            }
        }
        let home = if role == Role::Worker {
            DEPOTS[Resources::depot_index(position, faction)]
        } else {
            position
        };
        let stage = match role {
            Role::Worker => WORKER_SEEK,
            Role::Guard => GUARD_PATROL,
        };
        Self {
            id,
            faction,
            role,
            job: if role == Role::Worker {
                Job::Woodcutter
            } else {
                Job::Guard
            },
            position,
            home,
            target: position,
            heading: 0.0,
            stage,
            carrying: false,
            timer: 0,
            node: 0,
            cycle: 0,
            focus: position,
            moved: false,
            personal_target: position,
            personal_until: 0,
            personal_active: false,
            movement_limit: f32::INFINITY,
            crowd_budget: f32::INFINITY,
            waypoint: None,
            nav_from: usize::MAX,
            nav_goal: usize::MAX,
            nav_direct: false,
            heading_update: true,
            avoidance: Vec2::ZERO,
            attack_cooldown: random01(id.wrapping_add(77)) * 0.8,
            attack_flash: 0.0,
            respawn_remaining: 0.0,
            death_age: 0.0,
            feed_remaining: 10.0 + random01(id.wrapping_add(901)) * 20.0,
            cargo_source: None,
            delivery_depot: Resources::depot_index(home, faction),
            cargo_kind: FOOD,
            cargo_amount: 0,
            building_kind: 0,
            repairing: false,
            spawn_depot: depot,
            housed: true,
        }
    }

    fn set_target(&mut self, target: Vec2) {
        let target = target.clamp(Vec2::splat(-WORLD_HALF), Vec2::splat(WORLD_HALF));
        if target != self.target {
            self.waypoint = None;
            self.nav_direct = true;
        }
        self.target = target;
        if self.nav_direct {
            self.waypoint = Some(self.target);
        }
        let delta = self.target - self.position;
        if delta.length_squared() > 0.0001 {
            self.heading = delta.x.atan2(delta.y);
        }
    }

    fn advance(&mut self, step_size: f32, arrival: f32) -> bool {
        let goal_delta = self.movement_target() - self.position;
        let distance = goal_delta.length();
        // At large world coordinates, sub-millimeter steps can round to zero.
        if distance <= arrival + 0.001 {
            return true;
        }
        let direction = if self.nav_direct && self.avoidance == Vec2::ZERO {
            goal_delta / distance
        } else {
            let delta = self.waypoint.unwrap_or(self.target) - self.position;
            (delta.try_normalize().unwrap_or(Vec2::ZERO) + self.avoidance * 3.0)
                .try_normalize()
                .unwrap_or(Vec2::ZERO)
        };
        let mut step = step_size
            .min(10.0)
            .min((distance - arrival).max(0.0))
            .min(self.movement_limit)
            .min(self.crowd_budget);
        if !self.nav_direct {
            if let Some(waypoint) = self.waypoint {
                step = step.min(self.position.distance(waypoint));
            }
        }
        let next = self.position + direction * step;
        self.position = next;
        if self.heading_update {
            self.heading = direction.x.atan2(direction.y);
        }
        self.moved |= step > 0.0 && direction != Vec2::ZERO;
        false
    }

    fn movement_target(&self) -> Vec2 {
        if self.personal_active {
            self.personal_target
        } else {
            self.target
        }
    }
}

pub(super) const DEPOTS: [Vec2; 4] = [
    Vec2::new(-160.0, -120.0),
    Vec2::new(160.0, -120.0),
    Vec2::new(-160.0, 120.0),
    Vec2::new(160.0, 120.0),
];

// Place each building type in its own district, with space between buildings.
pub(super) fn building_position(depot: usize, kind: usize, index: u32) -> Vec2 {
    // Fill each district in a permuted order, leaving room between early buildings.
    let slot = (index % 256 * 35) % 256;
    let row = index / 256 * 8 + slot / 32;
    let x = (slot % 32 + 6) as f32 * 3.8 * if kind & 1 == 0 { -1.0 } else { 1.0 };
    let z = (row + 6) as f32 * 3.8 * if kind & 2 == 0 { -1.0 } else { 1.0 };
    DEPOTS[depot] + Vec2::new(x, z)
}
pub(super) struct Node {
    pub position: Vec2,
    pub remaining: AtomicU32,
    pub kind: usize,
    // 0: unclaimed; 1: a worker is planting; >= 2: growth completes at this tick.
    regrow_at: AtomicU64,
}

struct DepotStock {
    stock: [AtomicU64; RESOURCE_COUNT],
    buildings: [AtomicU32; BUILDING_COUNT],
    builds: [AtomicU32; BUILDING_COUNT],
    durability: AtomicU32,
    alert_until: AtomicU64,
    occupied: [AtomicU64; 2],
}
#[derive(Resource)]
pub(super) struct Resources {
    pub nodes: Vec<Node>,
    depots: [DepotStock; 4],
    pub grown: AtomicU64,
    pub fed: AtomicU64,
    pub hungry: AtomicU64,
    pub planted: AtomicU64,
    pub built: AtomicU64,
    pub shipped_resources: AtomicU64,
    pub delivered: AtomicU64,
    pub faction_delivered: [AtomicU64; 2],
    pub faction_kills: [AtomicU64; 2],
    pub refined: AtomicU64,
    pub repaired: AtomicU64,
    pub plundered: [AtomicU64; 2],
    pub spawn_blocked: AtomicU64,
    pub births: [AtomicU64; 2],
    pub role_changes: [AtomicU64; 2],
    intel: [AtomicU64; 2],
    pub recon_reports: [AtomicU64; 2],
    pub deaths: AtomicU64,
    pub respawns: AtomicU64,
    pub hits: AtomicU64,
    tick: AtomicU64,
}

impl Default for Resources {
    fn default() -> Self {
        let nodes = (0..NODE_SIDE * NODE_SIDE)
            .map(|index| Node {
                position: {
                    let x = index % NODE_SIDE;
                    let z = index / NODE_SIDE;
                    let seed = (z * 4 + x.min(NODE_SIDE - 1 - x)) as u32;
                    let mirror = if x < NODE_SIDE / 2 { -1.0 } else { 1.0 };
                    Vec2::new(
                        -385.0
                            + x as f32 * 110.0
                            + mirror * (random01(seed * 17 + 515) - 0.5) * 36.0,
                        -385.0 + z as f32 * 110.0 + (random01(seed * 23 + 711) - 0.5) * 36.0,
                    )
                },
                remaining: AtomicU32::new(NODE_CAPACITY),
                kind: match ((index / NODE_SIDE) * 4
                    + (index % NODE_SIDE).min(NODE_SIDE - 1 - index % NODE_SIDE))
                    % 10
                {
                    0..=4 => WOOD,
                    5..=7 => FOOD,
                    8 if index / NODE_SIDE != NODE_SIDE - 1 => STONE,
                    _ => METAL_ORE,
                },
                regrow_at: AtomicU64::new(0),
            })
            .collect();
        Self {
            nodes,
            depots: std::array::from_fn(|_| DepotStock {
                stock: [
                    AtomicU64::new(500),
                    AtomicU64::new(2_000),
                    AtomicU64::new(250),
                    AtomicU64::new(500),
                    AtomicU64::new(4_000),
                    AtomicU64::new(250),
                    AtomicU64::new(0),
                ],
                buildings: std::array::from_fn(|i| AtomicU32::new(u32::from(i != FORT))),
                builds: std::array::from_fn(|_| AtomicU32::new(0)),
                durability: AtomicU32::new(1000),
                alert_until: AtomicU64::new(0),
                occupied: std::array::from_fn(|_| AtomicU64::new(0)),
            }),
            grown: AtomicU64::new(0),
            fed: AtomicU64::new(0),
            hungry: AtomicU64::new(0),
            planted: AtomicU64::new(0),
            built: AtomicU64::new(0),
            shipped_resources: AtomicU64::new(0),
            delivered: AtomicU64::new(0),
            faction_delivered: std::array::from_fn(|_| AtomicU64::new(0)),
            faction_kills: std::array::from_fn(|_| AtomicU64::new(0)),
            refined: AtomicU64::new(0),
            repaired: AtomicU64::new(0),
            plundered: std::array::from_fn(|_| AtomicU64::new(0)),
            spawn_blocked: AtomicU64::new(0),
            births: std::array::from_fn(|_| AtomicU64::new(0)),
            role_changes: std::array::from_fn(|_| AtomicU64::new(0)),
            intel: std::array::from_fn(|_| AtomicU64::new(0)),
            recon_reports: std::array::from_fn(|_| AtomicU64::new(0)),
            deaths: AtomicU64::new(0),
            respawns: AtomicU64::new(0),
            hits: AtomicU64::new(0),
            tick: AtomicU64::new(0),
        }
    }
}

impl Resources {
    fn defense_target(&self, faction: Faction, position: Vec2, frame: u64) -> Option<Vec2> {
        faction
            .depot_indices()
            .into_iter()
            .filter(|&i| {
                self.depots[i].alert_until.load(Ordering::Relaxed) > frame
                    && position.distance_squared(DEPOTS[i]) < 150.0 * 150.0
            })
            .min_by(|&a, &b| {
                position
                    .distance_squared(DEPOTS[a])
                    .total_cmp(&position.distance_squared(DEPOTS[b]))
            })
            .map(|i| DEPOTS[i])
    }
    fn report_recon(&self, faction: Faction, position: Vec2, frame: u64) {
        let x = SpatialGrid::coordinate(position.x) as u64;
        let z = SpatialGrid::coordinate(position.y) as u64;
        let encoded = (frame.saturating_add(1) << 16) | (x << 8) | z;
        self.intel[faction.index()].fetch_max(encoded, Ordering::Relaxed);
        self.recon_reports[faction.index()].fetch_add(1, Ordering::Relaxed);
    }
    fn recon_target(&self, faction: Faction, _frame: u64) -> Option<Vec2> {
        let encoded = self.intel[faction.index()].load(Ordering::Relaxed);
        (encoded >> 16).checked_sub(1)?;
        let x = (encoded >> 8) & 0xff;
        let z = encoded & 0xff;
        Some(Vec2::new(
            x as f32 * CELL_WIDTH - WORLD_HALF + CELL_WIDTH * 0.5,
            z as f32 * CELL_WIDTH - WORLD_HALF + CELL_WIDTH * 0.5,
        ))
    }
    pub fn stocks(&self, faction: Faction) -> [u64; RESOURCE_COUNT] {
        std::array::from_fn(|kind| {
            faction
                .depot_indices()
                .iter()
                .map(|&i| self.depots[i].stock[kind].load(Ordering::Relaxed))
                .sum()
        })
    }
    pub fn settlement_stock(&self, depot: usize) -> [u64; RESOURCE_COUNT] {
        std::array::from_fn(|kind| self.depots[depot].stock[kind].load(Ordering::Relaxed))
    }
    pub fn settlement_population(&self, depot: usize) -> [u64; 2] {
        std::array::from_fn(|role| self.depots[depot].occupied[role].load(Ordering::Relaxed))
    }
    pub fn fort_level(&self, depot: usize) -> u32 {
        if self.depots[depot].durability.load(Ordering::Relaxed) == 0 {
            0
        } else {
            self.depots[depot].buildings[FORT].load(Ordering::Relaxed)
        }
    }
    pub fn building_level(&self, depot: usize, kind: usize) -> u32 {
        self.depots[depot].buildings[kind].load(Ordering::Relaxed)
    }
    pub fn durability(&self, depot: usize) -> u32 {
        self.depots[depot].durability.load(Ordering::Relaxed)
    }
    fn debit(stock: &AtomicU64, amount: u64) -> bool {
        stock
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                n.checked_sub(amount)
            })
            .is_ok()
    }
    fn depot_index(position: Vec2, faction: Faction) -> usize {
        faction
            .depot_indices()
            .into_iter()
            .min_by(|&a, &b| {
                position
                    .distance_squared(DEPOTS[a])
                    .total_cmp(&position.distance_squared(DEPOTS[b]))
            })
            .unwrap()
    }
    fn build_cost(kind: usize) -> [(usize, u64); 2] {
        match kind {
            HOME => [(WOOD, 10), (LUMBER, 5)],
            BARRACKS => [(LUMBER, 10), (BRICKS, 5)],
            REFINERY => [(WOOD, 10), (BRICKS, 10)],
            _ => [(WOOD, BUILD_WOOD), (STONE, BUILD_STONE)],
        }
    }
    fn claim_build(&self, depot: usize, kind: usize) -> bool {
        let d = &self.depots[depot];
        if d.builds[kind]
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < 8).then_some(n + 1)
            })
            .is_err()
        {
            return false;
        }
        let [(first, first_amount), (second, second_amount)] = Self::build_cost(kind);
        if !Self::debit(&d.stock[first], first_amount) {
            d.builds[kind].fetch_sub(1, Ordering::Relaxed);
            return false;
        }
        if !Self::debit(&d.stock[second], second_amount) {
            d.stock[first].fetch_add(first_amount, Ordering::Relaxed);
            d.builds[kind].fetch_sub(1, Ordering::Relaxed);
            return false;
        }
        true
    }
    fn cancel_build(&self, depot: usize, kind: usize) {
        let d = &self.depots[depot];
        for (resource, amount) in Self::build_cost(kind) {
            d.stock[resource].fetch_add(amount, Ordering::Relaxed);
        }
        d.builds[kind].fetch_sub(1, Ordering::Relaxed);
    }
    fn capacity(&self, depot: usize, role: Role) -> u64 {
        let (kind, per_building) = if role == Role::Worker {
            (HOME, HOME_CAPACITY)
        } else {
            (BARRACKS, BARRACKS_CAPACITY)
        };
        u64::from(self.building_level(depot, kind)) * per_building
    }
    fn spawn(&self, depot: usize, role: Role) -> bool {
        let d = &self.depots[depot];
        if d.durability.load(Ordering::Relaxed) == 0 {
            return false;
        }
        let index = usize::from(role == Role::Guard);
        let capacity = self.capacity(depot, role);
        if d.occupied[index]
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < capacity).then_some(n + 1)
            })
            .is_err()
        {
            return false;
        }
        let material = if role == Role::Guard { LUMBER } else { WOOD };
        if !Self::debit(&d.stock[RATIONS], 1) {
            d.occupied[index].fetch_sub(1, Ordering::Relaxed);
            return false;
        }
        if !Self::debit(&d.stock[material], 1) {
            d.stock[RATIONS].fetch_add(1, Ordering::Relaxed);
            d.occupied[index].fetch_sub(1, Ordering::Relaxed);
            return false;
        }
        true
    }
    fn refine(&self, depot: usize, raw: usize) -> bool {
        let d = &self.depots[depot];
        if d.durability.load(Ordering::Relaxed) == 0
            || d.buildings[REFINERY].load(Ordering::Relaxed) == 0
            || !Self::debit(&d.stock[raw], 1)
        {
            return false;
        }
        let produced = if raw == FOOD { 10 } else { 2 };
        d.stock[raw + 3].fetch_add(produced, Ordering::Relaxed);
        self.refined.fetch_add(1, Ordering::Relaxed);
        true
    }
    fn repair(&self, depot: usize) -> bool {
        let d = &self.depots[depot];
        if d.durability.load(Ordering::Relaxed) >= 1000 || !Self::debit(&d.stock[WOOD], 1) {
            return false;
        }
        if !Self::debit(&d.stock[BRICKS], 1) {
            d.stock[WOOD].fetch_add(1, Ordering::Relaxed);
            return false;
        }
        let result = d
            .durability
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < 1000).then_some((n + 100).min(1000))
            });
        if result.is_err() {
            d.stock[WOOD].fetch_add(1, Ordering::Relaxed);
            d.stock[BRICKS].fetch_add(1, Ordering::Relaxed);
            return false;
        }
        self.repaired.fetch_add(1, Ordering::Relaxed);
        true
    }
    fn grow(&self, frame: u64) {
        for node in &self.nodes {
            let ready = node.regrow_at.load(Ordering::Relaxed);
            if ready >= 2 && frame >= ready {
                node.remaining.fetch_add(NODE_CAPACITY, Ordering::Relaxed);
                self.grown
                    .fetch_add(u64::from(NODE_CAPACITY), Ordering::Relaxed);
                node.regrow_at.store(0, Ordering::Relaxed);
            }
        }
    }
    fn closest_kind(&self, position: Vec2, kind: usize) -> Option<usize> {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.kind == kind && n.remaining.load(Ordering::Relaxed) > 0)
            .min_by(|(_, a), (_, b)| {
                position
                    .distance_squared(a.position)
                    .total_cmp(&position.distance_squared(b.position))
            })
            .map(|(i, _)| i)
    }
    fn claim_plant(&self, position: Vec2) -> Option<usize> {
        let index = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| {
                (n.kind == WOOD || n.kind == FOOD)
                    && n.remaining.load(Ordering::Relaxed) == 0
                    && n.regrow_at.load(Ordering::Relaxed) == 0
            })
            .min_by(|(_, a), (_, b)| {
                position
                    .distance_squared(a.position)
                    .total_cmp(&position.distance_squared(b.position))
            })?
            .0;
        self.nodes[index]
            .regrow_at
            .compare_exchange(0, 1, Ordering::Relaxed, Ordering::Relaxed)
            .ok()
            .map(|_| index)
    }
    fn take(&self, index: usize) -> bool {
        self.nodes.get(index).is_some_and(|node| {
            node.remaining
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                    value.checked_sub(1)
                })
                .is_ok()
        })
    }
    pub fn remaining(&self) -> u64 {
        self.nodes
            .iter()
            .map(|node| u64::from(node.remaining.load(Ordering::Relaxed)))
            .sum()
    }
    pub fn initial_total(&self) -> u64 {
        self.nodes.len() as u64 * u64::from(NODE_CAPACITY)
    }
    pub fn node_fraction(&self, index: usize) -> f32 {
        self.nodes[index].remaining.load(Ordering::Relaxed) as f32 / NODE_CAPACITY as f32
    }
}

// Each faction/role has two independently rebuilt shards.
#[derive(Resource)]
pub(super) struct SpatialGrid {
    buckets: [Vec<Vec<Target>>; 8],
}
impl Default for SpatialGrid {
    fn default() -> Self {
        Self {
            buckets: std::array::from_fn(|_| (0..CELLS * CELLS).map(|_| Vec::new()).collect()),
        }
    }
}
impl SpatialGrid {
    fn coordinate(value: f32) -> usize {
        (((value + WORLD_HALF) / CELL_WIDTH).floor() as isize).clamp(0, CELLS as isize - 1) as usize
    }
    fn index(position: Vec2) -> usize {
        Self::coordinate(position.y) * CELLS + Self::coordinate(position.x)
    }
    fn bucket(role: Role, faction: Faction) -> usize {
        (faction.index() * 2 + usize::from(role == Role::Guard)) * 2
    }
    fn find(&self, position: Vec2, radius: f32, role: Role, faction: Faction) -> Option<Target> {
        let min_x = Self::coordinate(position.x - radius);
        let max_x = Self::coordinate(position.x + radius);
        let min_z = Self::coordinate(position.y - radius);
        let max_z = Self::coordinate(position.y + radius);
        let distance = radius * radius;
        let first = Self::bucket(role, faction);
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                for bucket in &self.buckets[first..first + 2] {
                    if let Some(found) = bucket[z * CELLS + x]
                        .iter()
                        .find(|other| position.distance_squared(other.position) <= distance)
                    {
                        return Some(*found);
                    }
                }
            }
        }
        None
    }
}

#[derive(Component)]
pub(super) struct BlueFaction;
#[derive(Component)]
pub(super) struct RedFaction;
#[derive(Component)]
pub(super) struct ShardA;
#[derive(Component)]
pub(super) struct ShardB;

macro_rules! behavior {
    ($name:ident, $kind:literal) => {
        #[derive(Component, Behavior)]
        #[behavior_policy = "state_based"]
        #[semantic(kind = $kind)]
        pub(super) struct $name {
            #[behavior_state]
            state: BehaviorState,
        }
    };
}
behavior!(WorkerAction, "AgentViewWorkerAction");
behavior!(GuardAction, "AgentViewGuardAction");

fn plan<T: Behavior + bevy_semantics::SemanticComponent>(behavior: &T) -> Plan {
    let mut builder = PlanBuilder::new();
    builder
        .begin_phase()
        .unwrap()
        .push_behavior(behavior)
        .unwrap()
        .end_phase()
        .unwrap();
    builder.build().unwrap()
}

#[derive(Resource)]
pub(super) struct RolePlans {
    worker: Plan,
    guard: Plan,
}
impl Default for RolePlans {
    fn default() -> Self {
        Self {
            worker: plan(&WorkerAction {
                state: BehaviorState::Inactive,
            }),
            guard: plan(&GuardAction {
                state: BehaviorState::Inactive,
            }),
        }
    }
}

// Reassign only between jobs, when no cargo or construction reservation is held.
pub(super) fn reassign_finished(
    agent: &mut Agent,
    health: &mut Health,
    resources: &Resources,
    policy: &FactionPolicy,
) -> Option<Role> {
    if !health.alive() || !agent.housed || agent.carrying {
        return None;
    }
    let original = role_for(agent.id);
    let desired = match original {
        Role::Worker
            if policy.military_share > 20 && hash(agent.id) % 80 < policy.military_share - 20 =>
        {
            Role::Guard
        }
        Role::Guard
            if policy.military_share < 20 && hash(agent.id) % 20 < 20 - policy.military_share =>
        {
            Role::Worker
        }
        _ => original,
    };
    if desired == agent.role {
        return None;
    }
    let depot = &resources.depots[agent.spawn_depot];
    if depot.durability.load(Ordering::Relaxed) == 0 {
        return None;
    }
    let new_slot = usize::from(desired == Role::Guard);
    let old_slot = usize::from(agent.role == Role::Guard);
    let capacity = resources.capacity(agent.spawn_depot, desired);
    if depot.occupied[new_slot]
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
            (n < capacity).then_some(n + 1)
        })
        .is_err()
    {
        return None;
    }
    if depot.occupied[old_slot]
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
        .is_err()
    {
        depot.occupied[new_slot].fetch_sub(1, Ordering::Relaxed);
        return None;
    }
    let old_max = health.max;
    let new_max = if desired == Role::Guard { 180 } else { 100 };
    let current = health.current.load(Ordering::Relaxed);
    health.max = new_max;
    health.current.store(
        ((u64::from(current) * u64::from(new_max) / u64::from(old_max)) as u32).max(1),
        Ordering::Relaxed,
    );
    agent.role = desired;
    agent.job = if desired == Role::Guard {
        Job::Guard
    } else {
        Job::Woodcutter
    };
    agent.stage = if desired == Role::Guard {
        GUARD_PATROL
    } else {
        WORKER_SEEK
    };
    agent.home = if desired == Role::Guard {
        agent.position
    } else {
        DEPOTS[Resources::depot_index(agent.position, agent.faction)]
    };
    agent.set_target(agent.position);
    resources.role_changes[agent.faction.index()].fetch_add(1, Ordering::Relaxed);
    Some(desired)
}

pub(super) fn change_role_behavior(
    commands: &mut Commands,
    entity: Entity,
    plan: &mut Plan,
    templates: &RolePlans,
    role: Role,
) {
    match role {
        Role::Worker => {
            *plan = templates.worker.clone();
            commands
                .entity(entity)
                .remove::<GuardAction>()
                .insert(WorkerAction {
                    state: BehaviorState::Inactive,
                });
        }
        Role::Guard => {
            *plan = templates.guard.clone();
            commands
                .entity(entity)
                .remove::<WorkerAction>()
                .insert(GuardAction {
                    state: BehaviorState::Inactive,
                });
        }
    }
}

pub(super) fn seed(mut commands: Commands, config: Res<Config>) {
    let worker = plan(&WorkerAction {
        state: BehaviorState::Inactive,
    });
    let guard = plan(&GuardAction {
        state: BehaviorState::Inactive,
    });
    macro_rules! seed_group {
        ($role:expr, $faction:expr, $marker:expr, $shard:expr, $bit:expr, $behavior:ident, $plan:expr) => {{
            let plan = $plan.clone();
            for id in (0..config.initial_agents.min(config.agents)).filter(|id| {
                role_for(*id as u32) == $role
                    && faction_for(*id as u32) == $faction
                    && hash(*id as u32) % 2 == $bit
            }) {
                commands.spawn((
                    Agent::new(id as u32, $role),
                    Health::new($role),
                    Perception::default(),
                    plan.clone(),
                    $behavior {
                        state: BehaviorState::Inactive,
                    },
                    $marker,
                    $shard,
                ));
            }
        }};
    }
    seed_group!(
        Role::Worker,
        Faction::Blue,
        BlueFaction,
        ShardA,
        0,
        WorkerAction,
        worker
    );
    seed_group!(
        Role::Worker,
        Faction::Blue,
        BlueFaction,
        ShardB,
        1,
        WorkerAction,
        worker
    );
    seed_group!(
        Role::Guard,
        Faction::Blue,
        BlueFaction,
        ShardA,
        0,
        GuardAction,
        guard
    );
    seed_group!(
        Role::Guard,
        Faction::Blue,
        BlueFaction,
        ShardB,
        1,
        GuardAction,
        guard
    );
    seed_group!(
        Role::Worker,
        Faction::Red,
        RedFaction,
        ShardA,
        0,
        WorkerAction,
        worker
    );
    seed_group!(
        Role::Worker,
        Faction::Red,
        RedFaction,
        ShardB,
        1,
        WorkerAction,
        worker
    );
    seed_group!(
        Role::Guard,
        Faction::Red,
        RedFaction,
        ShardA,
        0,
        GuardAction,
        guard
    );
    seed_group!(
        Role::Guard,
        Faction::Red,
        RedFaction,
        ShardB,
        1,
        GuardAction,
        guard
    );
}

pub(super) fn configure_resources(config: Res<Config>, mut resources: ResMut<Resources>) {
    let stride = 64 / config.resource_nodes;
    let mut index = 0_usize;
    resources.nodes.retain(|_| {
        let z = index / NODE_SIDE;
        let x = index % NODE_SIDE;
        index += 1;
        (z.min(NODE_SIDE - 1 - z) * 4 + x.min(NODE_SIDE - 1 - x)).is_multiple_of(stride)
    });
}

pub(super) fn init_housing(agents: Query<&Agent>, resources: Res<Resources>) {
    let mut counts = [[0_u64; 2]; 4];
    for agent in &agents {
        counts[agent.spawn_depot][usize::from(agent.role == Role::Guard)] += 1;
    }
    for (depot, counts) in resources.depots.iter().zip(counts) {
        for (index, (occupied, count)) in depot.occupied.iter().zip(counts).enumerate() {
            occupied.store(count, Ordering::Relaxed);
            let (kind, per_building) = if index == 0 {
                (HOME, HOME_CAPACITY)
            } else {
                (BARRACKS, BARRACKS_CAPACITY)
            };
            let needed = count.div_ceil(per_building).max(1).min(u32::MAX as u64) as u32;
            depot.buildings[kind].store(needed, Ordering::Relaxed);
            depot.builds[kind].store(0, Ordering::Relaxed);
        }
    }
}

#[derive(Resource, Default)]
pub(super) struct Recruitment {
    next: [usize; 4],
    initialized: bool,
}

// Each faction and role advances independently: one shortage cannot stall the other faction.
pub(super) fn recruit(
    mut commands: Commands,
    config: Res<Config>,
    frame: Res<SimulationFrame>,
    resources: Res<Resources>,
    plans: Res<RolePlans>,
    coordinators: Res<Coordinators>,
    agents: Query<&Agent>,
    mut recruitment: ResMut<Recruitment>,
) {
    if !frame.0.is_multiple_of(60) || agents.iter().len() >= config.agents {
        return;
    }
    if !recruitment.initialized {
        recruitment.next = [config.initial_agents.min(config.agents); 4];
        recruitment.initialized = true;
    }
    let budget = (agents.iter().len() / 1000).clamp(1, 128);
    let mut groups: [Vec<u32>; 8] = std::array::from_fn(|_| Vec::new());
    for category in 0..4 {
        let faction = if category < 2 {
            Faction::Blue
        } else {
            Faction::Red
        };
        let role = if category % 2 == 0 {
            Role::Worker
        } else {
            Role::Guard
        };
        let faction_soldiers: u64 = faction
            .depot_indices()
            .into_iter()
            .map(|i| resources.depots[i].occupied[1].load(Ordering::Relaxed))
            .sum();
        let faction_total: u64 = faction
            .depot_indices()
            .into_iter()
            .map(|i| {
                resources.depots[i]
                    .occupied
                    .iter()
                    .map(|v| v.load(Ordering::Relaxed))
                    .sum::<u64>()
            })
            .sum();
        let desired = u64::from(coordinators.0[faction.index()].military_share);
        let category_budget = if role == Role::Worker {
            budget * 4
        } else if faction_soldiers * 100 < faction_total * desired {
            budget * 4
        } else if faction_soldiers * 100 > faction_total * (desired + 3) {
            0
        } else {
            budget
        };
        for _ in 0..category_budget {
            let mut id = recruitment.next[category];
            while id < config.agents
                && (faction_for(id as u32) != faction || role_for(id as u32) != role)
            {
                id += 1;
            }
            recruitment.next[category] = id;
            if id >= config.agents {
                break;
            }
            let agent = Agent::new(id as u32, role);
            if !resources.spawn(agent.spawn_depot, role) {
                break;
            }
            recruitment.next[category] += 1;
            resources.births[faction.index()].fetch_add(1, Ordering::Relaxed);
            groups[category * 2 + hash(id as u32) as usize % 2].push(id as u32);
        }
    }
    macro_rules! spawn_group {
        ($group:expr, $role:expr, $faction:expr, $shard:expr, $behavior:ident, $plan:expr) => {{
            let template = $plan.clone();
            let ids = std::mem::take(&mut groups[$group]);
            for id in ids {
                commands.spawn((
                    Agent::new(id, $role),
                    Health::new($role),
                    Perception::default(),
                    template.clone(),
                    $behavior {
                        state: BehaviorState::Inactive,
                    },
                    $faction,
                    $shard,
                ));
            }
        }};
    }
    spawn_group!(
        0,
        Role::Worker,
        BlueFaction,
        ShardA,
        WorkerAction,
        plans.worker
    );
    spawn_group!(
        1,
        Role::Worker,
        BlueFaction,
        ShardB,
        WorkerAction,
        plans.worker
    );
    spawn_group!(
        2,
        Role::Guard,
        BlueFaction,
        ShardA,
        GuardAction,
        plans.guard
    );
    spawn_group!(
        3,
        Role::Guard,
        BlueFaction,
        ShardB,
        GuardAction,
        plans.guard
    );
    spawn_group!(
        4,
        Role::Worker,
        RedFaction,
        ShardA,
        WorkerAction,
        plans.worker
    );
    spawn_group!(
        5,
        Role::Worker,
        RedFaction,
        ShardB,
        WorkerAction,
        plans.worker
    );
    spawn_group!(6, Role::Guard, RedFaction, ShardA, GuardAction, plans.guard);
    spawn_group!(7, Role::Guard, RedFaction, ShardB, GuardAction, plans.guard);
}

pub(super) fn rebuild_grid(
    mut grid: ResMut<SpatialGrid>,
    bw_a: Query<(Entity, &Agent, &Health), (With<WorkerAction>, With<BlueFaction>, With<ShardA>)>,
    bw_b: Query<(Entity, &Agent, &Health), (With<WorkerAction>, With<BlueFaction>, With<ShardB>)>,
    bg_a: Query<(Entity, &Agent, &Health), (With<GuardAction>, With<BlueFaction>, With<ShardA>)>,
    bg_b: Query<(Entity, &Agent, &Health), (With<GuardAction>, With<BlueFaction>, With<ShardB>)>,
    rw_a: Query<(Entity, &Agent, &Health), (With<WorkerAction>, With<RedFaction>, With<ShardA>)>,
    rw_b: Query<(Entity, &Agent, &Health), (With<WorkerAction>, With<RedFaction>, With<ShardB>)>,
    rg_a: Query<(Entity, &Agent, &Health), (With<GuardAction>, With<RedFaction>, With<ShardA>)>,
    rg_b: Query<(Entity, &Agent, &Health), (With<GuardAction>, With<RedFaction>, With<ShardB>)>,
    resources: Res<Resources>,
    frame: Res<SimulationFrame>,
) {
    resources.tick.store(frame.0 as u64, Ordering::Relaxed);
    resources.grow(frame.0 as u64);
    let [a, b, c, d, e, f, g, h] = &mut grid.buckets;
    let pool = bevy_tasks::ComputeTaskPool::get_or_init(bevy_tasks::TaskPool::new);
    pool.scope(|scope| {
        macro_rules! rebuild {
            ($bucket:expr, $query:expr) => {{
                scope.spawn(async move {
                    for cell in $bucket.iter_mut() {
                        cell.clear();
                    }
                    for (entity, agent, health) in &$query {
                        if health.alive() {
                            $bucket[SpatialGrid::index(agent.position)].push(Target {
                                entity,
                                position: agent.position,
                            });
                        }
                    }
                });
            }};
        }
        rebuild!(a, bw_a);
        rebuild!(b, bw_b);
        rebuild!(c, bg_a);
        rebuild!(d, bg_b);
        rebuild!(e, rw_a);
        rebuild!(f, rw_b);
        rebuild!(g, rg_a);
        rebuild!(h, rg_b);
    });
}

fn on_schedule(agent: &Agent, frame: usize) -> bool {
    agent.id as usize % DECISION_INTERVAL == frame % DECISION_INTERVAL
}

fn flee_from(agent: &mut Agent, threat: Vec2, frame: usize) {
    let away =
        (agent.position - threat)
            .try_normalize()
            .unwrap_or(if agent.faction == Faction::Blue {
                -Vec2::X
            } else {
                Vec2::X
            });
    let home = DEPOTS[Resources::depot_index(agent.position, agent.faction)];
    let toward_home = (home - agent.position)
        .try_normalize()
        .unwrap_or(Vec2::ZERO);
    let target = (agent.position + (away + toward_home * 0.5).normalize_or_zero() * 24.0)
        .clamp(Vec2::splat(-WORLD_HALF), Vec2::splat(WORLD_HALF));
    agent.personal_target = target;
    agent.personal_until = frame.saturating_add(90);
    agent.personal_active = true;
}

pub(super) fn sense_workers(
    grid: Res<SpatialGrid>,
    frame: Res<SimulationFrame>,
    resources: Res<Resources>,
    coordinators: Res<Coordinators>,
    mut agents: Query<(&mut Agent, &Health), (With<WorkerAction>, Without<GuardAction>)>,
) {
    agents.par_iter_mut().for_each(|(mut agent, health)| {
        agent.personal_active = health.alive() && frame.0 < agent.personal_until;
        if !health.alive() || !on_schedule(&agent, frame.0) {
            return;
        }
        if let Some(threat) = grid.find(agent.position, 10.0, Role::Guard, agent.faction.enemy()) {
            if !coordinators.0[agent.faction.index()].hostile {
                resources.report_recon(agent.faction, threat.position, frame.0 as u64);
            }
            flee_from(&mut agent, threat.position, frame.0);
        }
    });
}

pub(super) fn sense_guards(
    grid: Res<SpatialGrid>,
    frame: Res<SimulationFrame>,
    resources: Res<Resources>,
    coordinators: Res<Coordinators>,
    mut agents: Query<(&Agent, &Health, &mut Perception), With<GuardAction>>,
) {
    agents
        .par_iter_mut()
        .for_each(|(agent, health, mut perception)| {
            if !health.alive() {
                *perception = Perception::default();
                return;
            }
            let enemy = agent.faction.enemy();
            if on_schedule(agent, frame.0)
                && (agent.job == Job::Recon || !coordinators.0[agent.faction.index()].hostile)
            {
                if let Some(found) = grid
                    .find(agent.position, 12.0, Role::Guard, enemy)
                    .or_else(|| grid.find(agent.position, 12.0, Role::Worker, enemy))
                {
                    resources.report_recon(agent.faction, found.position, frame.0 as u64);
                }
            }
            if !coordinators.0[agent.faction.index()].hostile {
                *perception = Perception::default();
                return;
            }
            perception.threat = grid
                .find(agent.position, THREAT_RADIUS, Role::Guard, enemy)
                .or_else(|| grid.find(agent.position, THREAT_RADIUS, Role::Worker, enemy));
            let scheduled = on_schedule(agent, frame.0);
            perception.defense = if scheduled && agent.job == Job::Guard {
                resources.defense_target(agent.faction, agent.position, frame.0 as u64)
            } else {
                None
            };
            perception.sighting = if perception.threat.is_none() && scheduled {
                let radius = if agent.job == Job::Guard
                    && agent.position.distance_squared(
                        DEPOTS[Resources::depot_index(agent.position, agent.faction)],
                    ) < 50.0 * 50.0
                {
                    12.0
                } else {
                    NOTICE_RADIUS
                };
                grid.find(agent.position, radius, Role::Guard, enemy)
                    .or_else(|| grid.find(agent.position, radius, Role::Worker, enemy))
                    .map(|t| t.position)
            } else {
                None
            };
        });
}

fn select_worker_job(agent: &Agent, policy: FactionPolicy) -> Job {
    let roll = hash(agent.id.wrapping_add(agent.cycle.wrapping_mul(313))) % 100;
    if roll < 10 {
        Job::Transport
    } else if roll < 22 {
        Job::Refiner
    } else if roll < 38 {
        Job::Builder
    } else if roll < 44 {
        Job::Forester
    } else if roll < if policy.ration_shortage { 75 } else { 60 } {
        match policy.priority {
            FOOD => Job::Farmer,
            STONE => Job::Miner,
            _ => Job::Woodcutter,
        }
    } else if roll < 75 {
        Job::Farmer
    } else if roll < 90 {
        Job::Woodcutter
    } else {
        Job::Miner
    }
}

pub(super) fn decide_workers(
    resources: Res<Resources>,
    frame: Res<SimulationFrame>,
    coordinators: Res<Coordinators>,
    mut agents: Query<(&mut Agent, &Health), (With<WorkerAction>, Without<GuardAction>)>,
) {
    agents.par_iter_mut().for_each(|(mut agent, health)| {
        if !health.alive()
            || agent.personal_active
            || agent.stage != WORKER_SEEK
            || !on_schedule(&agent, frame.0)
        {
            return;
        }
        agent.job = select_worker_job(&agent, coordinators.0[agent.faction.index()]);
        let depot = Resources::depot_index(agent.position, agent.faction);
        match agent.job {
            Job::Transport => {
                let [a, b] = agent.faction.depot_indices();
                let best = (0..RESOURCE_COUNT)
                    .filter_map(|kind| {
                        let x = resources.depots[a].stock[kind].load(Ordering::Relaxed);
                        let y = resources.depots[b].stock[kind].load(Ordering::Relaxed);
                        let (source, destination, surplus, deficit) =
                            if x >= y { (a, b, x, y) } else { (b, a, y, x) };
                        (surplus >= FOOD_SHIPMENT
                            && surplus
                                > deficit.saturating_add(if kind == FOOD || kind == RATIONS {
                                    1000
                                } else {
                                    50
                                }))
                        .then_some((
                            surplus - deficit,
                            source,
                            destination,
                            kind,
                        ))
                    })
                    .max_by_key(|entry| entry.0);
                if let Some((_, source, destination, kind)) = best {
                    agent.node = source;
                    agent.delivery_depot = destination;
                    agent.cargo_kind = kind;
                    agent.cargo_amount = FOOD_SHIPMENT;
                    let target = depot_service_point(source, &agent);
                    agent.set_target(target);
                    agent.stage = WORKER_TRAVEL;
                    return;
                }
            }
            Job::Refiner => {
                let d = &resources.depots[depot];
                let population = d
                    .occupied
                    .iter()
                    .map(|n| n.load(Ordering::Relaxed))
                    .sum::<u64>();
                let raw = if d.stock[RATIONS].load(Ordering::Relaxed)
                    < population.saturating_mul(2) + 100
                {
                    FOOD
                } else if d.stock[LUMBER].load(Ordering::Relaxed) < population / 3 + 100 {
                    WOOD
                } else if d.stock[BRICKS].load(Ordering::Relaxed) < population / 4 + 50 {
                    STONE
                } else {
                    [WOOD, FOOD, STONE][hash(agent.id ^ agent.cycle) as usize % 3]
                };
                agent.node = depot;
                agent.cargo_kind = raw;
                let target = depot_service_point(depot, &agent);
                agent.set_target(target);
                agent.stage = WORKER_REFINE_TRAVEL;
                return;
            }
            Job::Builder => {
                let d = &resources.depots[depot];
                if d.durability.load(Ordering::Relaxed) < 900 {
                    agent.node = depot;
                    agent.repairing = true;
                    let target = depot_service_point(depot, &agent);
                    agent.set_target(target);
                    agent.stage = WORKER_BUILD_TRAVEL;
                    return;
                }
                let workers = d.occupied[0].load(Ordering::Relaxed);
                let soldiers = d.occupied[1].load(Ordering::Relaxed);
                let planned = |kind: usize| {
                    u64::from(
                        d.buildings[kind].load(Ordering::Relaxed)
                            + d.builds[kind].load(Ordering::Relaxed),
                    )
                };
                let kind = if workers * 10 >= planned(HOME) * HOME_CAPACITY * 8 {
                    Some(HOME)
                } else if soldiers * 10 >= planned(BARRACKS) * BARRACKS_CAPACITY * 8 {
                    Some(BARRACKS)
                } else if planned(REFINERY) < ((workers + soldiers) / 500).max(1) {
                    Some(REFINERY)
                } else if planned(FORT) < soldiers.div_ceil(64).max(1) {
                    Some(FORT)
                } else {
                    None
                };
                if let Some(kind) = kind.filter(|&kind| resources.claim_build(depot, kind)) {
                    agent.node = depot;
                    agent.building_kind = kind;
                    agent.repairing = false;
                    let target = depot_service_point(depot, &agent);
                    agent.set_target(target);
                    agent.stage = WORKER_BUILD_TRAVEL;
                    return;
                }
            }
            Job::Forester => {
                if let Some(index) = resources.claim_plant(agent.position) {
                    agent.node = index;
                    let target = service_point(resources.nodes[index].position, &agent, 4.0, 9.0);
                    agent.set_target(target);
                    agent.stage = WORKER_PLANT_TRAVEL;
                    return;
                }
            }
            job => {
                if let Some(kind) = job.harvest_kind() {
                    let selected = if job == Job::Miner && hash(agent.id ^ agent.cycle) % 2 == 0 {
                        resources
                            .closest_kind(agent.position, METAL_ORE)
                            .or_else(|| resources.closest_kind(agent.position, STONE))
                    } else {
                        resources.closest_kind(agent.position, kind).or_else(|| {
                            (job == Job::Miner)
                                .then(|| resources.closest_kind(agent.position, METAL_ORE))
                                .flatten()
                        })
                    };
                    if let Some(index) = selected {
                        agent.node = index;
                        let target =
                            service_point(resources.nodes[index].position, &agent, 4.0, 9.0);
                        agent.set_target(target);
                        agent.stage = WORKER_TRAVEL;
                        return;
                    }
                }
            }
        }
        if agent.position.distance_squared(agent.target) < 2.0 {
            agent.cycle = agent.cycle.wrapping_add(1);
            let target = patrol_target(&agent);
            agent.set_target(target);
        }
    });
}

fn patrol_target(agent: &Agent) -> Vec2 {
    let seed = agent.id.wrapping_add(agent.cycle.wrapping_mul(101));
    agent.home
        + Vec2::new(
            random01(seed) * 36.0 - 18.0,
            random01(seed.wrapping_add(13)) * 36.0 - 18.0,
        )
}

pub(super) fn decide_guards(
    frame: Res<SimulationFrame>,
    coordinators: Res<Coordinators>,
    mut agents: Query<
        (&mut Agent, &Health, &Perception),
        (With<GuardAction>, Without<WorkerAction>),
    >,
) {
    agents
        .par_iter_mut()
        .for_each(|(mut agent, health, perception)| {
            if !health.alive() {
                return;
            }
            agent.personal_active = frame.0 < agent.personal_until;
            if on_schedule(&agent, frame.0) && health.fraction() < 0.3 {
                if let Some(threat) = perception
                    .threat
                    .map(|target| target.position)
                    .or(perception.sighting)
                {
                    flee_from(&mut agent, threat, frame.0);
                }
            }
            if agent.personal_active {
                return;
            }
            // Raiders fight nearby enemies without abandoning their depot run or cargo.
            if matches!(agent.stage, GUARD_RAID | GUARD_RAID_RETURN) {
                return;
            }
            if let Some(threat) = perception.threat {
                agent.stage = GUARD_CHASE;
                agent.timer = 45;
                agent.set_target(threat.position);
            } else if let Some(depot) = perception.defense.filter(|_| perception.sighting.is_none())
            {
                if agent.stage != GUARD_INVESTIGATE || agent.focus != depot {
                    agent.stage = GUARD_INVESTIGATE;
                    agent.timer = 1200;
                    agent.focus = depot;
                    let offset = Vec2::new(
                        random01(agent.id) * 24.0 - 12.0,
                        random01(agent.id.wrapping_add(19)) * 24.0 - 12.0,
                    );
                    agent.set_target(depot + offset);
                }
            } else if on_schedule(&agent, frame.0) && agent.stage != GUARD_CHASE {
                match perception.sighting {
                    Some(sighting)
                        if agent.stage != GUARD_INVESTIGATE || agent.focus != sighting =>
                    {
                        agent.stage = GUARD_INVESTIGATE;
                        agent.timer = 60;
                        agent.focus = sighting;
                        agent.set_target(sighting);
                    }
                    None if agent.stage == GUARD_PATROL
                        && agent.position.distance_squared(agent.target) < 2.0 =>
                    {
                        agent.cycle = agent.cycle.wrapping_add(1);
                        let policy = coordinators.0[agent.faction.index()];
                        let roll = hash(agent.id.wrapping_add(agent.cycle.wrapping_mul(131))) % 100;
                        agent.job = if roll < policy.raid_share {
                            Job::Raider
                        } else if roll < policy.raid_share + policy.recon_share {
                            Job::Recon
                        } else {
                            Job::Guard
                        };
                        let target = if agent.job == Job::Raider && policy.hostile {
                            agent.stage = GUARD_RAID;
                            policy.raid_target
                        } else if agent.job == Job::Recon {
                            let seed = agent.id.wrapping_add(agent.cycle.wrapping_mul(7919));
                            Vec2::new(
                                (random01(seed) * 2.0 - 1.0) * WORLD_HALF * 0.9,
                                (random01(seed.wrapping_add(997)) * 2.0 - 1.0) * WORLD_HALF * 0.9,
                            )
                        } else {
                            let depot =
                                DEPOTS[Resources::depot_index(agent.position, agent.faction)];
                            let seed = agent.id.wrapping_add(agent.cycle.wrapping_mul(101));
                            depot
                                + Vec2::new(
                                    random01(seed) * 30.0 - 15.0,
                                    random01(seed.wrapping_add(13)) * 30.0 - 15.0,
                                )
                        };
                        agent.set_target(target);
                    }
                    _ => {}
                }
            }
        });
}

#[allow(clippy::collapsible_match)] // Mutable method calls cannot be used in match guards.
fn worker_step(agent: &mut Agent, resources: &Resources, step: f32) -> bool {
    match agent.stage {
        WORKER_SEEK => {
            agent.advance(step * 0.5, 1.0);
        }
        WORKER_TRAVEL => {
            if agent.advance(step, NODE_REACH) {
                if agent.job == Job::Transport {
                    if Resources::debit(
                        &resources.depots[agent.node].stock[agent.cargo_kind],
                        agent.cargo_amount,
                    ) {
                        agent.carrying = true;
                        agent.cargo_source = Some(agent.node);
                        agent.stage = WORKER_RETURN;
                        let target = depot_service_point(agent.delivery_depot, agent);
                        agent.set_target(target);
                    } else {
                        agent.stage = WORKER_SEEK;
                        agent.cycle = agent.cycle.wrapping_add(1);
                    }
                } else {
                    agent.stage = WORKER_GATHER;
                    agent.timer = 25 + (hash(agent.id ^ agent.cycle) % 90) as u16;
                }
            }
        }
        WORKER_GATHER => {
            agent.timer = agent.timer.saturating_sub(1);
            if agent.timer == 0 {
                if resources.take(agent.node) {
                    agent.carrying = true;
                    agent.cargo_source = None;
                    agent.delivery_depot = Resources::depot_index(agent.home, agent.faction);
                    agent.stage = WORKER_RETURN;
                    let target = depot_service_point(agent.delivery_depot, agent);
                    agent.set_target(target);
                } else {
                    agent.stage = WORKER_SEEK;
                }
            }
        }
        WORKER_RETURN => {
            if agent.advance(step, 3.0) {
                if agent.carrying {
                    if agent.cargo_source.take().is_some() {
                        resources.depots[agent.delivery_depot].stock[agent.cargo_kind]
                            .fetch_add(agent.cargo_amount, Ordering::Relaxed);
                        resources
                            .shipped_resources
                            .fetch_add(agent.cargo_amount, Ordering::Relaxed);
                    } else {
                        resources.delivered.fetch_add(1, Ordering::Relaxed);
                        resources.faction_delivered[agent.faction.index()]
                            .fetch_add(1, Ordering::Relaxed);
                        resources.depots[agent.delivery_depot].stock
                            [resources.nodes[agent.node].kind]
                            .fetch_add(1, Ordering::Relaxed);
                    }
                }
                agent.carrying = false;
                agent.stage = WORKER_SEEK;
                agent.cycle = agent.cycle.wrapping_add(1);
                return true;
            }
        }
        WORKER_REFINE_TRAVEL => {
            if agent.advance(step, 8.0) {
                agent.stage = WORKER_REFINE;
                agent.timer = 90;
            }
        }
        WORKER_REFINE => {
            agent.timer = agent.timer.saturating_sub(1);
            if agent.timer == 0 {
                resources.refine(agent.node, agent.cargo_kind);
                agent.stage = WORKER_SEEK;
                agent.cycle = agent.cycle.wrapping_add(1);
                return true;
            }
        }
        WORKER_PLANT_TRAVEL => {
            if agent.advance(step, NODE_REACH) {
                agent.stage = WORKER_PLANT;
                agent.timer = 180;
            }
        }
        WORKER_PLANT => {
            agent.timer = agent.timer.saturating_sub(1);
            if agent.timer == 0 {
                let ready = resources
                    .tick
                    .load(Ordering::Relaxed)
                    .saturating_add(1800)
                    .max(2);
                resources.nodes[agent.node]
                    .regrow_at
                    .store(ready, Ordering::Relaxed);
                resources.planted.fetch_add(1, Ordering::Relaxed);
                agent.stage = WORKER_SEEK;
                return true;
            }
        }
        WORKER_BUILD_TRAVEL => {
            if agent.advance(step, 8.0) {
                agent.stage = WORKER_BUILD;
                agent.timer = 180;
            }
        }
        WORKER_BUILD => {
            agent.timer = agent.timer.saturating_sub(1);
            if agent.timer == 0 {
                if agent.repairing {
                    resources.repair(agent.node);
                } else {
                    resources.depots[agent.node].buildings[agent.building_kind]
                        .fetch_add(1, Ordering::Relaxed);
                    let _ = resources.depots[agent.node].builds[agent.building_kind].fetch_update(
                        Ordering::Relaxed,
                        Ordering::Relaxed,
                        |n| n.checked_sub(1),
                    );
                    resources.built.fetch_add(1, Ordering::Relaxed);
                }
                agent.stage = WORKER_SEEK;
                agent.cycle = agent.cycle.wrapping_add(1);
                return true;
            }
        }
        _ => {}
    }
    false
}

fn guard_step(agent: &mut Agent, resources: &Resources, step: f32) -> bool {
    match agent.stage {
        GUARD_CHASE | GUARD_INVESTIGATE => {
            agent.timer = agent.timer.saturating_sub(1);
            let arrived = agent.advance(
                step * if agent.stage == GUARD_CHASE { 1.6 } else { 1.1 },
                0.8,
            );
            if arrived && agent.stage == GUARD_INVESTIGATE && agent.timer > 0 {
                agent.cycle = agent.cycle.wrapping_add(1);
                let seed = agent.id.wrapping_add(agent.cycle.wrapping_mul(101));
                let target = agent.focus
                    + Vec2::new(
                        random01(seed) * 6.0 - 3.0,
                        random01(seed.wrapping_add(13)) * 6.0 - 3.0,
                    );
                agent.set_target(target);
            }
            if agent.timer == 0 {
                agent.stage = GUARD_PATROL;
                agent.cycle = agent.cycle.wrapping_add(1);
                return true;
            }
        }
        GUARD_PATROL => {
            agent.advance(step * 0.8, 1.0);
        }
        GUARD_RAID => {
            let enemy_depot = Resources::depot_index(agent.position, agent.faction.enemy());
            let tick = resources.tick.load(Ordering::Relaxed);
            if agent.position.distance_squared(DEPOTS[enemy_depot]) < 75.0 * 75.0
                && (agent.id as u64).wrapping_add(tick).is_multiple_of(30)
            {
                resources.depots[enemy_depot]
                    .alert_until
                    .fetch_max(tick.saturating_add(180), Ordering::Relaxed);
            }
            if agent.advance(step * 1.2, 8.0) {
                if agent.position.distance_squared(DEPOTS[enemy_depot]) > 16.0 * 16.0 {
                    agent.stage = GUARD_INVESTIGATE;
                    agent.focus = agent.target;
                    agent.timer = 120;
                    return false;
                }
                let depot = &resources.depots[enemy_depot];
                let _ = depot
                    .durability
                    .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                        Some(n.saturating_sub(50))
                    });
                if let Some(kind) =
                    (0..RESOURCE_COUNT).max_by_key(|&i| depot.stock[i].load(Ordering::Relaxed))
                {
                    let amount = depot.stock[kind].load(Ordering::Relaxed).min(FOOD_SHIPMENT);
                    if amount > 0 && Resources::debit(&depot.stock[kind], amount) {
                        agent.carrying = true;
                        agent.cargo_source = Some(enemy_depot);
                        agent.cargo_kind = kind;
                        agent.cargo_amount = amount;
                    }
                }
                agent.delivery_depot = Resources::depot_index(agent.position, agent.faction);
                agent.stage = GUARD_RAID_RETURN;
                let target = depot_service_point(agent.delivery_depot, agent);
                agent.set_target(target);
            }
        }
        GUARD_RAID_RETURN => {
            if agent.advance(step * 1.2, 8.0) {
                if agent.carrying {
                    resources.depots[agent.delivery_depot].stock[agent.cargo_kind]
                        .fetch_add(agent.cargo_amount, Ordering::Relaxed);
                    resources.plundered[agent.faction.index()]
                        .fetch_add(agent.cargo_amount, Ordering::Relaxed);
                }
                agent.carrying = false;
                agent.cargo_source = None;
                agent.stage = GUARD_PATROL;
                return true;
            }
        }
        _ => {}
    }
    false
}

// Death and respawn reuse the same entity and behavior component. One in-flight
// worker resource is returned to its source so the resource accounting remains exact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LifeStatus {
    Alive,
    Dead,
    Respawned,
}

fn update_life(agent: &mut Agent, health: &Health, resources: &Resources, dt: f32) -> LifeStatus {
    if health.alive() {
        return LifeStatus::Alive;
    }
    let role = agent.role;
    if agent.stage != DEAD {
        if role == Role::Worker {
            if matches!(agent.stage, WORKER_PLANT_TRAVEL | WORKER_PLANT) {
                resources.nodes[agent.node]
                    .regrow_at
                    .store(0, Ordering::Relaxed);
            } else if matches!(agent.stage, WORKER_BUILD_TRAVEL | WORKER_BUILD) && !agent.repairing
            {
                resources.cancel_build(agent.node, agent.building_kind);
            }
        }
        if agent.carrying {
            if let Some(source) = agent.cargo_source.take() {
                resources.depots[source].stock[agent.cargo_kind]
                    .fetch_add(agent.cargo_amount, Ordering::Relaxed);
            } else if role == Role::Worker {
                resources.nodes[agent.node]
                    .remaining
                    .fetch_add(1, Ordering::Relaxed);
            }
        }
        agent.carrying = false;
        if agent.housed {
            let slot = usize::from(role == Role::Guard);
            let _ = resources.depots[agent.spawn_depot].occupied[slot].fetch_update(
                Ordering::Relaxed,
                Ordering::Relaxed,
                |n| Some(n.saturating_sub(1)),
            );
            agent.housed = false;
        }
        agent.stage = DEAD;
        agent.respawn_remaining = 5.0;
        agent.death_age = 0.0;
    }
    agent.death_age += dt;
    agent.respawn_remaining = (agent.respawn_remaining - dt).max(0.0);
    if agent.respawn_remaining == 0.0 {
        if !resources.spawn(agent.spawn_depot, role) {
            resources.spawn_blocked.fetch_add(1, Ordering::Relaxed);
            agent.respawn_remaining = 1.0;
            return LifeStatus::Dead;
        }
        let id = agent.id;
        let next_cycle = agent.cycle.wrapping_add(1);
        *agent = Agent::new(id, role);
        agent.cycle = next_cycle;
        health.current.store(health.max, Ordering::Relaxed);
        resources.respawns.fetch_add(1, Ordering::Relaxed);
        return LifeStatus::Respawned;
    }
    LifeStatus::Dead
}

fn try_attack(
    agent: &mut Agent,
    perception: &Perception,
    targets: &Query<&Health>,
    resources: &Resources,
    dt: f32,
) {
    agent.attack_cooldown = (agent.attack_cooldown - dt).max(0.0);
    if agent.attack_cooldown > 0.0 {
        return;
    }
    if agent.role == Role::Worker {
        return;
    }
    let target = perception.threat;
    let damage: u32 = 40;
    let Some(target) = target else {
        return;
    };
    if agent.position.distance_squared(target.position) > THREAT_RADIUS * THREAT_RADIUS {
        return;
    }
    let Ok(victim) = targets.get(target.entity) else {
        return;
    };
    if !victim.alive() {
        return;
    }
    let depot = Resources::depot_index(target.position, agent.faction.enemy());
    let forts = resources.fort_level(depot);
    let damage = if target.position.distance_squared(DEPOTS[depot]) < 30.0 * 30.0 {
        damage.saturating_sub(forts.min(10) * 3).max(1)
    } else {
        damage
    };
    if let Some(killed) = victim.damage(damage) {
        resources.hits.fetch_add(1, Ordering::Relaxed);
        if killed {
            resources.deaths.fetch_add(1, Ordering::Relaxed);
            resources.faction_kills[agent.faction.index()].fetch_add(1, Ordering::Relaxed);
        }
        agent.attack_flash = 0.16;
        agent.attack_cooldown = 0.8;
    }
}

fn upkeep(agent: &mut Agent, health: &Health, resources: &Resources, dt: f32) {
    agent.feed_remaining -= dt;
    if agent.feed_remaining > 0.0 {
        return;
    }
    agent.feed_remaining += 20.0;
    let depot = Resources::depot_index(agent.position, agent.faction);
    if Resources::debit(&resources.depots[depot].stock[RATIONS], 1) {
        resources.fed.fetch_add(1, Ordering::Relaxed);
    } else {
        resources.hungry.fetch_add(1, Ordering::Relaxed);
        if health.damage(5) == Some(true) {
            resources.deaths.fetch_add(1, Ordering::Relaxed);
        }
    }
}

macro_rules! execute {
    ($fn:ident, $behavior:ident, $other_a:ident, $step:expr) => {
        pub(super) fn $fn(
            resources: Res<Resources>,
            config: Res<Config>,
            time: Res<Time<Fixed>>,
            writer: ParallelBehaviorTransitionWriter<$behavior>,
            targets: Query<&Health>,
            mut agents: Query<
                (Entity, &mut Agent, &mut $behavior, &Health, &Perception),
                Without<$other_a>,
            >,
        ) {
            let dt = time.delta_secs().clamp(0.0, 0.05);
            let step = config.speed * dt;
            agents.par_iter_mut().for_each_init(
                || writer.local(),
                |writer, (entity, mut agent, mut action, health, perception)| {
                    agent.moved = false;
                    agent.attack_flash = (agent.attack_flash - dt).max(0.0);
                    if !action.state.is_active() {
                        return;
                    }
                    match update_life(&mut agent, health, &resources, dt) {
                        LifeStatus::Dead => return,
                        LifeStatus::Respawned => {
                            let from = action.state;
                            action.state = BehaviorState::Success;
                            writer.push(entity, from, BehaviorState::Success);
                            return;
                        }
                        LifeStatus::Alive => {}
                    }
                    if action.state == BehaviorState::Start {
                        action.state = BehaviorState::Running;
                    }
                    upkeep(&mut agent, health, &resources, dt);
                    if !health.alive() {
                        return;
                    }
                    if agent.personal_active {
                        agent.advance(step * 1.25, 1.0);
                        return;
                    }
                    try_attack(&mut agent, perception, &targets, &resources, dt);
                    if ($step)(&mut agent, &resources, step) {
                        action.state = BehaviorState::Success;
                        writer.push(entity, BehaviorState::Running, BehaviorState::Success);
                    }
                },
            );
        }
    };
}
execute!(execute_workers, WorkerAction, GuardAction, worker_step);
execute!(execute_guards, GuardAction, WorkerAction, guard_step);
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depot_service_points_spread_work_across_the_perimeter() {
        let mut cells = std::collections::HashSet::new();
        for id in 0..1000 {
            let agent = Agent::new(id, Role::Worker);
            let position = depot_service_point(0, &agent);
            assert!((15.9..=24.1).contains(&position.distance(DEPOTS[0])));
            cells.insert((
                (position.x / 4.0).floor() as i32,
                (position.y / 4.0).floor() as i32,
            ));
        }
        assert!(
            cells.len() > 80,
            "workers should not converge on the depot corners"
        );
    }

    #[test]
    fn resource_count_setting_preserves_all_resource_types() {
        let mut app = App::new();
        app.insert_resource(Config {
            agents: 100,
            initial_agents: 20,
            resource_nodes: 16,
            faction_colors: [[0.08, 0.65, 1.0, 1.0], [1.0, 0.25, 0.20, 1.0]],
            frames: 0,
            warmup: 0,
            snapshot_every: 1,
            workers: 2,
            speed: SPEED,
            sim_speed: 1.0,
            view: 1,
            capture: None,
            capture_frame: 0,
            headless: true,
            fixed_step: true,
        })
        .init_resource::<Resources>()
        .add_systems(Update, configure_resources);
        app.update();
        let resources = app.world().resource::<Resources>();
        assert_eq!(resources.nodes.len(), 16);
        assert!([WOOD, FOOD, STONE, METAL_ORE]
            .into_iter()
            .all(|kind| resources.nodes.iter().any(|node| node.kind == kind)));
        assert_eq!(resources.remaining(), resources.initial_total());
    }

    #[test]
    fn miners_collect_ore_and_foresters_do_not_regrow_it() {
        let mut app = App::new();
        app.init_resource::<Resources>()
            .init_resource::<Coordinators>()
            .init_resource::<SimulationFrame>()
            .add_systems(Update, decide_workers);
        let id = (0..10_000)
            .find(|&id| role_for(id) == Role::Worker && hash(id) % 100 >= 90 && hash(id) % 2 == 0)
            .unwrap();
        app.world_mut().resource_mut::<SimulationFrame>().0 = id as usize % DECISION_INTERVAL;
        let entity = app
            .world_mut()
            .spawn((
                Agent::new(id, Role::Worker),
                Health::new(Role::Worker),
                WorkerAction {
                    state: BehaviorState::Running,
                },
            ))
            .id();
        app.update();
        let node = app.world().get::<Agent>(entity).unwrap().node;
        assert_eq!(
            app.world().resource::<Resources>().nodes[node].kind,
            METAL_ORE
        );
        let resources = app.world().resource::<Resources>();
        let mut worker = Agent::new(id, Role::Worker);
        worker.job = Job::Miner;
        worker.node = node;
        worker.stage = WORKER_GATHER;
        worker.timer = 1;
        assert!(!worker_step(&mut worker, resources, 0.0));
        assert!(worker.carrying);
        let destination = worker.delivery_depot;
        worker.position = worker.target;
        assert!(worker_step(&mut worker, resources, 0.0));
        assert_eq!(
            resources.depots[destination].stock[METAL_ORE].load(Ordering::Relaxed),
            1
        );
        for node in &resources.nodes {
            node.remaining.store(0, Ordering::Relaxed);
            if node.kind == WOOD || node.kind == FOOD {
                node.regrow_at.store(1, Ordering::Relaxed);
            }
        }
        assert!(resources.claim_plant(Vec2::ZERO).is_none());
    }

    #[test]
    fn faction_can_reassign_a_worker_when_soldier_housing_is_available() {
        let resources = Resources::default();
        let mut worker = Agent::new(0, Role::Worker);
        let mut health = Health::new(Role::Worker);
        health.current.store(50, Ordering::Relaxed);
        let depot = worker.spawn_depot;
        resources.depots[depot].occupied[0].store(1, Ordering::Relaxed);
        let mut policy = Coordinators::default().0[0];
        policy.military_share = 30;
        assert_eq!(
            reassign_finished(&mut worker, &mut health, &resources, &policy),
            Some(Role::Guard)
        );
        assert_eq!(health.current.load(Ordering::Relaxed), 90);
        assert_eq!(
            resources.depots[depot].occupied[0].load(Ordering::Relaxed),
            0
        );
        assert_eq!(
            resources.depots[depot].occupied[1].load(Ordering::Relaxed),
            1
        );
        assert_eq!(resources.role_changes[0].load(Ordering::Relaxed), 1);
    }

    #[test]
    fn workers_flee_danger_then_resume_their_faction_job() {
        let mut app = App::new();
        app.init_resource::<SpatialGrid>()
            .init_resource::<Resources>()
            .init_resource::<Coordinators>()
            .init_resource::<Metrics>()
            .init_resource::<SimulationFrame>()
            .init_resource::<Navigation>()
            .add_systems(Update, (rebuild_grid, sense_workers, route).chain());
        app.world_mut().resource_mut::<Coordinators>().0[0].hostile = true;
        let mut worker = Agent::new(0, Role::Worker);
        worker.position = Vec2::ZERO;
        worker.stage = WORKER_BUILD;
        worker.job = Job::Builder;
        worker.set_target(Vec2::new(50.0, 0.0));
        let worker_entity = app
            .world_mut()
            .spawn((
                worker,
                Health::new(Role::Worker),
                WorkerAction {
                    state: BehaviorState::Running,
                },
                BlueFaction,
                ShardA,
            ))
            .id();
        let mut enemy = Agent::new(19, Role::Guard);
        enemy.position = Vec2::X;
        app.world_mut().spawn((
            enemy,
            Health::new(Role::Guard),
            GuardAction {
                state: BehaviorState::Running,
            },
            RedFaction,
            ShardA,
        ));
        app.update();
        {
            let mut worker = app.world_mut().get_mut::<Agent>(worker_entity).unwrap();
            assert!(worker.personal_active);
            assert_eq!(worker.job, Job::Builder);
            assert_eq!(worker.stage, WORKER_BUILD);
            assert_eq!(worker.target, Vec2::new(50.0, 0.0));
            worker.advance(1.0, 0.0);
            assert!(worker.position.distance(Vec2::X) > 1.0);
        }
        app.world_mut().resource_mut::<SimulationFrame>().0 = 100;
        app.update();
        let worker = app.world().get::<Agent>(worker_entity).unwrap();
        assert!(!worker.personal_active);
        assert_eq!(worker.stage, WORKER_BUILD);
        assert_eq!(worker.movement_target(), Vec2::new(50.0, 0.0));
    }

    #[test]
    fn wounded_raiders_retreat_without_losing_their_team_assignment() {
        let mut app = App::new();
        app.init_resource::<SimulationFrame>()
            .init_resource::<Coordinators>()
            .add_systems(Update, decide_guards);
        app.world_mut().resource_mut::<SimulationFrame>().0 = 2;
        let mut guard = Agent::new(8, Role::Guard);
        guard.job = Job::Raider;
        guard.stage = GUARD_RAID;
        guard.set_target(DEPOTS[1]);
        let health = Health::new(Role::Guard);
        health.damage(140);
        let entity = app
            .world_mut()
            .spawn((
                guard,
                health,
                Perception {
                    sighting: Some(Vec2::ZERO),
                    ..default()
                },
                GuardAction {
                    state: BehaviorState::Running,
                },
            ))
            .id();
        app.update();
        let guard = app.world().get::<Agent>(entity).unwrap();
        assert!(guard.personal_active);
        assert_eq!(guard.job, Job::Raider);
        assert_eq!(guard.stage, GUARD_RAID);
        assert_eq!(guard.target, DEPOTS[1]);
    }

    #[test]
    fn construction_is_not_capped_at_four_buildings() {
        let resources = Resources::default();
        let mut builder = Agent::new(0, Role::Worker);
        for _ in 0..6 {
            assert!(resources.claim_build(0, FORT));
            builder.node = 0;
            builder.building_kind = FORT;
            builder.repairing = false;
            builder.stage = WORKER_BUILD;
            builder.timer = 1;
            worker_step(&mut builder, &resources, 0.0);
        }
        assert_eq!(resources.building_level(0, FORT), 6);
        assert_eq!(resources.depots[0].builds[FORT].load(Ordering::Relaxed), 0);
    }

    #[test]
    fn recruitment_obeys_housing_and_supplies_independently_for_each_faction() {
        let mut app = App::new();
        app.insert_resource(Config {
            agents: 100,
            initial_agents: 20,
            resource_nodes: 64,
            faction_colors: [[0.08, 0.65, 1.0, 1.0], [1.0, 0.25, 0.20, 1.0]],
            frames: 0,
            warmup: 0,
            snapshot_every: 1,
            workers: 2,
            speed: SPEED,
            sim_speed: 1.0,
            view: 1,
            capture: None,
            capture_frame: 0,
            headless: true,
            fixed_step: true,
        })
        .init_resource::<Resources>()
        .init_resource::<Metrics>()
        .init_resource::<SimulationFrame>()
        .init_resource::<RolePlans>()
        .init_resource::<Recruitment>()
        .init_resource::<Coordinators>()
        .add_systems(Startup, (seed, init_housing).chain())
        .add_systems(Update, recruit);
        for depot in Faction::Blue.depot_indices() {
            app.world().resource::<Resources>().depots[depot].stock[RATIONS]
                .store(0, Ordering::Relaxed);
        }
        app.update();
        let resources = app.world().resource::<Resources>();
        assert_eq!(resources.births[0].load(Ordering::Relaxed), 0);
        assert!(resources.births[1].load(Ordering::Relaxed) > 0);
        let mut query = app.world_mut().query::<&Agent>();
        let agents: Vec<_> = query.iter(app.world()).collect();
        assert!(agents.len() > 20 && agents.len() <= 100);
        assert!(agents
            .iter()
            .filter(|agent| agent.id >= 20)
            .all(|agent| agent.faction == Faction::Red));
    }

    #[test]
    fn health_damage_reports_death_once_without_underflow() {
        let health = Health::new(Role::Worker);
        assert_eq!(health.damage(40), Some(false));
        assert_eq!(health.damage(60), Some(true));
        assert_eq!(health.damage(10), None);
        assert_eq!(health.current.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn concurrent_damage_reports_only_one_death() {
        let health = Health::new(Role::Worker);
        let deaths = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..16 {
                scope.spawn(|| {
                    for _ in 0..20 {
                        if health.damage(1) == Some(true) {
                            deaths.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                });
            }
        });
        assert_eq!(health.current.load(Ordering::Relaxed), 0);
        assert_eq!(deaths.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn respawn_reuses_entity_state_and_returns_a_worker_load() {
        let resources = Resources::default();
        let mut agent = Agent::new(0, Role::Worker);
        let health = Health::new(Role::Worker);
        assert!(resources.take(0));
        agent.node = 0;
        agent.carrying = true;
        assert_eq!(health.damage(health.max), Some(true));
        assert_eq!(
            update_life(&mut agent, &health, &resources, 0.0),
            LifeStatus::Dead
        );
        assert_eq!(agent.stage, DEAD);
        assert!(!agent.carrying);
        assert_eq!(resources.remaining(), resources.initial_total());
        assert_eq!(
            update_life(&mut agent, &health, &resources, 5.1),
            LifeStatus::Respawned
        );
        assert!(health.alive());
        assert_eq!(agent.id, 0);
        assert_eq!(agent.stage, WORKER_SEEK);
        assert_eq!(resources.respawns.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn registered_behavior_recovers_after_respawn() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_secs_f64(1.0 / 60.0),
            ))
            .insert_resource(Config {
                agents: 1,
                initial_agents: 1,
                resource_nodes: 64,
                faction_colors: [[0.08, 0.65, 1.0, 1.0], [1.0, 0.25, 0.20, 1.0]],
                frames: 0,
                warmup: 0,
                snapshot_every: 1,
                workers: 1,
                speed: SPEED,
                sim_speed: 1.0,
                view: 1,
                capture: None,
                capture_frame: 180,
                headless: true,
                fixed_step: false,
            })
            .init_resource::<Resources>()
            .init_resource::<Coordinators>()
            .init_resource::<RolePlans>()
            .init_resource::<Metrics>()
            .init_resource::<SimulationFrame>()
            .add_plugins(BehaviorsPlugin)
            .register_behavior_lifecycle::<WorkerAction>()
            .register_behavior_transitions::<WorkerAction>()
            .add_systems(FixedUpdate, execute_workers)
            .add_systems(PostUpdate, restart.after(BehaviorsSet::Advance));
        let health = Health::new(Role::Worker);
        health.current.store(0, Ordering::Relaxed);
        let entity = app
            .world_mut()
            .spawn((
                Agent::new(0, Role::Worker),
                health,
                Perception::default(),
                WorkerAction {
                    state: BehaviorState::Inactive,
                },
                plan(&WorkerAction {
                    state: BehaviorState::Inactive,
                }),
            ))
            .id();
        app.finish();
        app.cleanup();
        app.update();
        let previous_run = app.world().get::<Plan>(entity).unwrap().run_id().unwrap();
        for _ in 0..310 {
            app.update();
        }
        assert!(app.world().get::<Health>(entity).unwrap().alive());
        assert_eq!(app.world().get::<Agent>(entity).unwrap().stage, WORKER_SEEK);
        assert_eq!(
            app.world()
                .resource::<Resources>()
                .respawns
                .load(Ordering::Relaxed),
            1
        );
        assert_eq!(
            app.world().get::<Plan>(entity).unwrap().state(),
            PlanState::Running
        );
        assert_ne!(
            app.world().get::<Plan>(entity).unwrap().run_id(),
            Some(previous_run)
        );
        assert!(app.world().resource::<PlanErrorQueue>().is_empty());
    }

    #[test]
    fn worker_collects_and_delivers_once() {
        let resources = Resources::default();
        let mut agent = Agent::new(0, Role::Worker);
        agent.node = 0;
        agent.position = resources.nodes[0].position;
        agent.stage = WORKER_GATHER;
        agent.timer = 1;
        assert!(!worker_step(&mut agent, &resources, SPEED / 60.0));
        assert!(agent.carrying);
        assert_eq!(agent.stage, WORKER_RETURN);
        assert_eq!(
            resources.nodes[0].remaining.load(Ordering::Relaxed),
            NODE_CAPACITY - 1
        );
        agent.position = agent.target;
        assert!(worker_step(&mut agent, &resources, SPEED / 60.0));
        assert!(!agent.carrying);
        assert_eq!(resources.delivered.load(Ordering::Relaxed), 1);
        assert_eq!(agent.stage, WORKER_SEEK);
    }

    #[test]
    fn guard_returns_to_patrol_after_chase_expires() {
        let mut agent = Agent::new(9, Role::Guard);
        agent.stage = GUARD_CHASE;
        agent.timer = 1;
        assert!(guard_step(&mut agent, &Resources::default(), SPEED / 60.0));
        assert_eq!(agent.stage, GUARD_PATROL);
    }

    #[test]
    fn investigating_guard_keeps_searching_after_reaching_a_sighting() {
        let mut agent = Agent::new(9, Role::Guard);
        agent.stage = GUARD_INVESTIGATE;
        agent.timer = 30;
        agent.focus = Vec2::ZERO;
        agent.position = Vec2::ZERO;
        agent.target = Vec2::ZERO;
        assert!(!guard_step(&mut agent, &Resources::default(), SPEED / 60.0));
        assert_eq!(agent.stage, GUARD_INVESTIGATE);
        assert!(agent.target.distance_squared(agent.position) > 0.01);
    }

    #[test]
    fn movement_speed_is_in_world_units_per_second() {
        let mut agent = Agent::new(0, Role::Worker);
        agent.position = Vec2::ZERO;
        agent.set_target(Vec2::new(100.0, 0.0));
        for _ in 0..60 {
            agent.advance(SPEED / 60.0, 0.0);
        }
        assert!((agent.position.x - SPEED).abs() < 0.001);
    }

    #[test]
    fn direct_diagonal_movement_keeps_the_requested_speed() {
        let mut agent = Agent::new(0, Role::Worker);
        agent.position = Vec2::ZERO;
        agent.nav_direct = true;
        agent.set_target(Vec2::splat(100.0));
        for _ in 0..60 {
            agent.advance(SPEED / 60.0, 0.0);
        }
        assert!((agent.position.length() - SPEED).abs() < 0.001);
        assert!((agent.position.x - agent.position.y).abs() < 0.001);
    }

    #[test]
    fn worker_searches_around_home_when_all_resources_are_depleted() {
        let mut app = App::new();
        app.init_resource::<Resources>()
            .init_resource::<Coordinators>()
            .init_resource::<Metrics>()
            .init_resource::<SimulationFrame>()
            .add_systems(Update, decide_workers);
        for node in &app.world().resource::<Resources>().nodes {
            node.remaining.store(0, Ordering::Relaxed);
        }
        let mut agent = Agent::new(6, Role::Worker);
        agent.position = Vec2::ZERO;
        agent.home = Vec2::ZERO;
        agent.target = Vec2::ZERO;
        let entity = app
            .world_mut()
            .spawn((
                agent,
                Health::new(Role::Worker),
                WorkerAction {
                    state: BehaviorState::Running,
                },
            ))
            .id();
        app.update();
        let mut agent = app.world_mut().get_mut::<Agent>(entity).unwrap();
        assert!(agent.target.distance_squared(Vec2::ZERO) > 2.0);
        // The worker stays in its search state and can move while no node is available.
        let resources = Resources::default();
        worker_step(&mut agent, &resources, SPEED / 60.0);
        assert!(agent.moved);
        assert_eq!(agent.stage, WORKER_SEEK);
    }

    #[test]
    fn planting_reserves_once_and_regrows_after_delay() {
        let resources = Resources::default();
        resources.nodes[0].remaining.store(0, Ordering::Relaxed);
        let position = resources.nodes[0].position;
        assert_eq!(resources.claim_plant(position), Some(0));
        assert_ne!(resources.claim_plant(position), Some(0));
        let mut agent = Agent::new(0, Role::Worker);
        agent.node = 0;
        agent.stage = WORKER_PLANT;
        agent.timer = 1;
        resources.tick.store(100, Ordering::Relaxed);
        assert!(worker_step(&mut agent, &resources, 0.0));
        resources.grow(1899);
        assert_eq!(resources.nodes[0].remaining.load(Ordering::Relaxed), 0);
        resources.grow(1900);
        assert_eq!(
            resources.nodes[0].remaining.load(Ordering::Relaxed),
            NODE_CAPACITY
        );
        assert_eq!(
            resources.grown.load(Ordering::Relaxed),
            u64::from(NODE_CAPACITY)
        );
    }

    #[test]
    fn construction_reserves_refunds_and_completes() {
        let resources = Resources::default();
        let before = resources.stocks(Faction::Blue);
        assert!(resources.claim_build(0, FORT));
        resources.cancel_build(0, FORT);
        assert_eq!(resources.stocks(Faction::Blue), before);
        assert!(resources.claim_build(0, FORT));
        let mut agent = Agent::new(0, Role::Worker);
        agent.node = 0;
        agent.stage = WORKER_BUILD;
        agent.timer = 1;
        assert!(worker_step(&mut agent, &resources, 0.0));
        assert_eq!(resources.fort_level(0), 1);
        assert_eq!(
            resources.stocks(Faction::Blue)[WOOD],
            before[WOOD] - BUILD_WOOD
        );
        assert_eq!(
            resources.stocks(Faction::Blue)[STONE],
            before[STONE] - BUILD_STONE
        );
    }

    #[test]
    fn upkeep_consumes_food_or_damages_unfed_workers() {
        let resources = Resources::default();
        let mut agent = Agent::new(0, Role::Worker);
        let health = Health::new(Role::Worker);
        let depot = Resources::depot_index(agent.position, agent.faction);
        agent.feed_remaining = 0.0;
        let before = resources.depots[depot].stock[RATIONS].load(Ordering::Relaxed);
        upkeep(&mut agent, &health, &resources, 0.0);
        assert_eq!(
            resources.depots[depot].stock[RATIONS].load(Ordering::Relaxed),
            before - 1
        );
        resources.depots[depot].stock[RATIONS].store(0, Ordering::Relaxed);
        agent.feed_remaining = 0.0;
        upkeep(&mut agent, &health, &resources, 0.0);
        assert_eq!(health.current.load(Ordering::Relaxed), 95);
        assert_eq!(resources.hungry.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn surplus_food_is_shipped_to_an_understocked_depot() {
        let mut app = App::new();
        app.init_resource::<Resources>()
            .init_resource::<Coordinators>()
            .init_resource::<Metrics>()
            .init_resource::<SimulationFrame>()
            .add_systems(Update, decide_workers);
        app.world().resource::<Resources>().depots[2].stock[FOOD].store(0, Ordering::Relaxed);
        let mut agent = Agent::new(0, Role::Worker);
        agent.position = DEPOTS[0];
        let entity = app
            .world_mut()
            .spawn((
                agent,
                Health::new(Role::Worker),
                WorkerAction {
                    state: BehaviorState::Running,
                },
            ))
            .id();
        app.update();
        let mut agent = app.world_mut().entity_mut(entity).take::<Agent>().unwrap();
        assert_eq!(agent.delivery_depot, 2);
        let resources = app.world().resource::<Resources>();
        agent.position = agent.target;
        assert!(!worker_step(&mut agent, resources, 0.0));
        assert_eq!(agent.cargo_source, Some(0));
        agent.position = agent.target;
        assert!(worker_step(&mut agent, resources, 0.0));
        assert_eq!(
            resources.depots[2].stock[FOOD].load(Ordering::Relaxed),
            FOOD_SHIPMENT
        );
        assert_eq!(
            resources.shipped_resources.load(Ordering::Relaxed),
            FOOD_SHIPMENT
        );
    }

    #[test]
    fn faction_and_role_counts_match_even_for_partial_groups() {
        assert_eq!(
            population_counts(500_000),
            [200_000, 50_000, 200_000, 50_000]
        );
        for count in 0..60 {
            let mut actual = [0; 4];
            for id in 0..count as u32 {
                actual[faction_for(id).index() * 2 + usize::from(role_for(id) == Role::Guard)] += 1;
            }
            assert_eq!(population_counts(count), actual);
        }
    }

    #[test]
    fn enemy_search_excludes_allies_across_cell_boundaries() {
        let mut grid = SpatialGrid::default();
        let point = Vec2::new(-0.1, -0.1);
        let target = Target {
            entity: Entity::from_raw_u32(1).unwrap(),
            position: point,
        };
        grid.buckets[SpatialGrid::bucket(Role::Worker, Faction::Blue)][SpatialGrid::index(point)]
            .push(target);
        assert_eq!(
            grid.find(Vec2::new(0.1, 0.1), 0.3, Role::Worker, Faction::Blue),
            Some(target)
        );
        assert_eq!(
            grid.find(Vec2::new(0.1, 0.1), 0.3, Role::Worker, Faction::Red),
            None
        );
        assert_eq!(
            grid.find(Vec2::new(0.1, 0.1), 0.2, Role::Worker, Faction::Blue),
            None
        );
    }

    #[test]
    fn faction_stock_and_depots_are_isolated() {
        let resources = Resources::default();
        let red_before = resources.stocks(Faction::Red);
        let mut blue = Agent::new(0, Role::Worker);
        blue.node = 0;
        blue.position = resources.nodes[0].position;
        blue.stage = WORKER_GATHER;
        blue.timer = 1;
        worker_step(&mut blue, &resources, 0.0);
        blue.position = blue.target;
        worker_step(&mut blue, &resources, 0.0);
        assert_eq!(resources.stocks(Faction::Red), red_before);
        for faction in [Faction::Blue, Faction::Red] {
            for pos in [Vec2::new(-470.0, 0.0), Vec2::new(470.0, 0.0)] {
                assert!(faction
                    .depot_indices()
                    .contains(&Resources::depot_index(pos, faction)));
            }
        }
        let blue_before = resources.stocks(Faction::Blue);
        let red_before = resources.stocks(Faction::Red);
        let mut red = Agent::new(10, Role::Worker);
        red.position = DEPOTS[0];
        red.feed_remaining = 0.0;
        upkeep(&mut red, &Health::new(Role::Worker), &resources, 0.0);
        assert_eq!(resources.stocks(Faction::Blue), blue_before);
        assert_eq!(
            resources.stocks(Faction::Red)[RATIONS],
            red_before[RATIONS] - 1
        );
    }

    #[test]
    fn both_factions_can_be_selected_for_worker_jobs() {
        for faction in [Faction::Blue, Faction::Red] {
            let policy = Coordinators::default().0[faction.index()];
            let mut seen = [false; 7];
            for id in
                (0..10_000).filter(|&id| faction_for(id) == faction && role_for(id) == Role::Worker)
            {
                let agent = Agent::new(id, Role::Worker);
                seen[select_worker_job(&agent, policy) as usize] = true;
            }
            assert!(seen.into_iter().all(|value| value));
        }
    }

    #[test]
    fn coordinators_choose_priorities_independently() {
        let mut app = App::new();
        app.init_resource::<Resources>()
            .init_resource::<Metrics>()
            .init_resource::<SimulationFrame>()
            .init_resource::<Coordinators>()
            .add_systems(Update, coordinate_factions);
        for i in Faction::Blue.depot_indices() {
            app.world().resource::<Resources>().depots[i].stock[FOOD].store(0, Ordering::Relaxed);
        }
        for i in Faction::Red.depot_indices() {
            app.world().resource::<Resources>().depots[i].stock[WOOD].store(0, Ordering::Relaxed);
        }
        app.update();
        let policies = &app.world().resource::<Coordinators>().0;
        assert_eq!(policies[0].priority, FOOD);
        assert_ne!(policies[1].priority, FOOD);
        assert!(!policies[0].hostile && !policies[1].hostile);
        app.world()
            .resource::<Resources>()
            .report_recon(Faction::Blue, DEPOTS[3], 60);
        app.world_mut().resource_mut::<SimulationFrame>().0 = 60;
        app.update();
        assert!(
            app.world().resource::<Coordinators>().0[0]
                .raid_target
                .distance(DEPOTS[3])
                < CELL_WIDTH
        );
        assert!(app.world().resource::<Coordinators>().0[0].hostile);
        assert!(!app.world().resource::<Coordinators>().0[1].hostile);
    }

    #[test]
    fn faction_policies_drive_worker_and_guard_targets() {
        let mut app = App::new();
        app.init_resource::<Resources>()
            .init_resource::<Metrics>()
            .init_resource::<SimulationFrame>()
            .init_resource::<Coordinators>()
            .add_systems(Update, (decide_workers, decide_guards));
        app.world_mut().resource_mut::<Coordinators>().0[1].priority = STONE;
        let worker_id = (10..10_000)
            .find(|&id| {
                faction_for(id) == Faction::Red
                    && role_for(id) == Role::Worker
                    && (44..60).contains(&(hash(id) % 100))
            })
            .unwrap();
        let guard_id = (10..10_000)
            .find(|&id| {
                faction_for(id) == Faction::Red
                    && role_for(id) == Role::Guard
                    && hash(id.wrapping_add(131)) % 100 < 30
                    && id % 6 == worker_id % 6
            })
            .unwrap();
        app.world_mut().resource_mut::<Coordinators>().0[1].hostile = true;
        app.world_mut().resource_mut::<Coordinators>().0[1].raid_share = 30;
        app.world_mut().resource_mut::<SimulationFrame>().0 =
            worker_id as usize % DECISION_INTERVAL;
        let worker = app
            .world_mut()
            .spawn((
                Agent::new(worker_id, Role::Worker),
                Health::new(Role::Worker),
                WorkerAction {
                    state: BehaviorState::Running,
                },
            ))
            .id();
        let guard = app
            .world_mut()
            .spawn((
                Agent::new(guard_id, Role::Guard),
                Health::new(Role::Guard),
                Perception::default(),
                GuardAction {
                    state: BehaviorState::Running,
                },
            ))
            .id();
        app.update();
        let selected = app.world().get::<Agent>(worker).unwrap().node;
        assert_eq!(
            app.world().resource::<Resources>().nodes[selected].kind,
            STONE
        );
        assert_eq!(
            app.world().get::<Agent>(guard).unwrap().target,
            app.world().resource::<Coordinators>().0[1].raid_target
        );
    }

    #[test]
    fn opposing_guards_react_immediately_and_ignore_allied_workers() {
        let mut app = App::new();
        app.init_resource::<SpatialGrid>()
            .init_resource::<Resources>()
            .init_resource::<Coordinators>()
            .init_resource::<Metrics>()
            .init_resource::<SimulationFrame>()
            .add_systems(Update, (rebuild_grid, sense_guards, decide_guards).chain());
        let mut blue = Agent::new(9, Role::Guard);
        blue.position = Vec2::ZERO;
        let mut red = Agent::new(19, Role::Guard);
        red.position = Vec2::new(0.2, 0.0);
        let mut ally = Agent::new(0, Role::Worker);
        ally.position = Vec2::new(0.1, 0.0);
        let blue_id = app
            .world_mut()
            .spawn((
                blue,
                Health::new(Role::Guard),
                Perception::default(),
                GuardAction {
                    state: BehaviorState::Running,
                },
                BlueFaction,
                ShardA,
            ))
            .id();
        let red_id = app
            .world_mut()
            .spawn((
                red,
                Health::new(Role::Guard),
                Perception::default(),
                GuardAction {
                    state: BehaviorState::Running,
                },
                RedFaction,
                ShardA,
            ))
            .id();
        let ally_id = app
            .world_mut()
            .spawn((
                ally,
                Health::new(Role::Worker),
                Perception::default(),
                WorkerAction {
                    state: BehaviorState::Running,
                },
                BlueFaction,
                ShardA,
            ))
            .id();
        app.update();
        assert!(app
            .world()
            .get::<Perception>(blue_id)
            .unwrap()
            .threat
            .is_none());
        assert_eq!(
            app.world().get::<Agent>(blue_id).unwrap().stage,
            GUARD_PATROL
        );
        app.world_mut().resource_mut::<Coordinators>().0[0].hostile = true;
        app.world_mut().resource_mut::<Coordinators>().0[1].hostile = true;
        app.update();
        assert_eq!(
            app.world().get::<Agent>(blue_id).unwrap().stage,
            GUARD_CHASE
        );
        assert_eq!(app.world().get::<Agent>(red_id).unwrap().stage, GUARD_CHASE);
        assert_eq!(
            app.world()
                .get::<Perception>(blue_id)
                .unwrap()
                .threat
                .unwrap()
                .entity,
            red_id
        );
        assert_ne!(
            app.world()
                .get::<Perception>(blue_id)
                .unwrap()
                .threat
                .unwrap()
                .entity,
            ally_id
        );
    }

    #[test]
    fn parallel_grid_refreshes_positions_and_excludes_dead_or_despawned_agents() {
        let mut app = App::new();
        app.init_resource::<SpatialGrid>()
            .init_resource::<Resources>()
            .init_resource::<Metrics>()
            .init_resource::<SimulationFrame>()
            .add_systems(Update, rebuild_grid);
        let mut blue = Agent::new(0, Role::Worker);
        blue.position = Vec2::new(-30.0, 10.0);
        let blue_entity = app
            .world_mut()
            .spawn((
                blue,
                Health::new(Role::Worker),
                WorkerAction {
                    state: BehaviorState::Running,
                },
                BlueFaction,
                ShardA,
            ))
            .id();
        let mut red = Agent::new(18, Role::Guard);
        red.position = Vec2::new(30.0, 10.0);
        let red_entity = app
            .world_mut()
            .spawn((
                red,
                Health::new(Role::Guard),
                GuardAction {
                    state: BehaviorState::Running,
                },
                RedFaction,
                ShardA,
            ))
            .id();
        app.update();
        let grid = app.world().resource::<SpatialGrid>();
        assert_eq!(
            grid.find(Vec2::new(-30.0, 10.0), 0.1, Role::Worker, Faction::Blue)
                .unwrap()
                .entity,
            blue_entity
        );
        assert_eq!(
            grid.find(Vec2::new(30.0, 10.0), 0.1, Role::Guard, Faction::Red)
                .unwrap()
                .entity,
            red_entity
        );

        app.world_mut()
            .get_mut::<Agent>(blue_entity)
            .unwrap()
            .position = Vec2::new(-10.0, 10.0);
        app.world()
            .get::<Health>(red_entity)
            .unwrap()
            .current
            .store(0, Ordering::Relaxed);
        app.update();
        let grid = app.world().resource::<SpatialGrid>();
        assert!(grid
            .find(Vec2::new(-30.0, 10.0), 0.1, Role::Worker, Faction::Blue)
            .is_none());
        assert_eq!(
            grid.find(Vec2::new(-10.0, 10.0), 0.1, Role::Worker, Faction::Blue)
                .unwrap()
                .entity,
            blue_entity
        );
        assert!(grid
            .find(Vec2::new(30.0, 10.0), 0.1, Role::Guard, Faction::Red)
            .is_none());
        app.world_mut().despawn(blue_entity);
        app.update();
        assert!(app
            .world()
            .resource::<SpatialGrid>()
            .find(Vec2::new(-10.0, 10.0), 0.1, Role::Worker, Faction::Blue)
            .is_none());
    }

    #[test]
    fn factions_start_separated_and_remain_unaware_until_contact() {
        for id in 0..10_000 {
            let agent = Agent::new(id, role_for(id));
            match agent.faction {
                Faction::Blue => assert!(agent.position.x <= -18.0),
                Faction::Red => assert!(agent.position.x >= 18.0),
            }
            assert!(agent.position.is_finite());
        }
        let mut app = App::new();
        app.init_resource::<Resources>()
            .init_resource::<Metrics>()
            .init_resource::<SimulationFrame>()
            .init_resource::<Coordinators>()
            .add_systems(Update, coordinate_factions);
        app.update();
        assert!(!app.world().resource::<Coordinators>().0[0].hostile);
        app.world_mut().resource_mut::<SimulationFrame>().0 = 6000;
        app.update();
        assert!(app
            .world()
            .resource::<Coordinators>()
            .0
            .iter()
            .all(|p| !p.hostile));
    }

    #[test]
    fn refinery_building_repair_and_spawn_require_and_account_for_materials() {
        let resources = Resources::default();
        let depot = &resources.depots[0];
        let wood = depot.stock[WOOD].load(Ordering::Relaxed);
        let lumber = depot.stock[LUMBER].load(Ordering::Relaxed);
        assert!(resources.refine(0, WOOD));
        assert_eq!(depot.stock[WOOD].load(Ordering::Relaxed), wood - 1);
        assert_eq!(depot.stock[LUMBER].load(Ordering::Relaxed), lumber + 2);
        assert!(resources.claim_build(0, HOME));
        let mut builder = Agent::new(0, Role::Worker);
        builder.node = 0;
        builder.stage = WORKER_BUILD;
        builder.building_kind = HOME;
        builder.timer = 1;
        assert!(worker_step(&mut builder, &resources, 0.0));
        assert_eq!(resources.building_level(0, HOME), 2);
        depot.durability.store(800, Ordering::Relaxed);
        assert!(resources.repair(0));
        assert_eq!(resources.durability(0), 900);
        let food = depot.stock[RATIONS].load(Ordering::Relaxed);
        assert!(resources.spawn(0, Role::Worker));
        assert_eq!(depot.stock[RATIONS].load(Ordering::Relaxed), food - 1);
        depot.stock[RATIONS].store(0, Ordering::Relaxed);
        let occupied = depot.occupied[0].load(Ordering::Relaxed);
        assert!(!resources.spawn(0, Role::Worker));
        assert_eq!(depot.occupied[0].load(Ordering::Relaxed), occupied);
        depot.occupied[1].store(resources.capacity(0, Role::Guard), Ordering::Relaxed);
        assert!(!resources.spawn(0, Role::Guard));
    }

    #[test]
    fn raider_damages_enemy_depot_and_delivers_loot_home() {
        let resources = Resources::default();
        let mut raider = Agent::new(9, Role::Guard);
        raider.job = Job::Raider;
        raider.stage = GUARD_RAID;
        raider.position = DEPOTS[1];
        raider.target = DEPOTS[1];
        let initial = resources.stocks(Faction::Red);
        assert!(!guard_step(&mut raider, &resources, 0.0));
        assert_eq!(raider.stage, GUARD_RAID_RETURN);
        assert_eq!(resources.durability(1), 950);
        let kind = raider.cargo_kind;
        assert_eq!(
            resources.stocks(Faction::Red)[kind],
            initial[kind] - FOOD_SHIPMENT
        );
        let destination = raider.delivery_depot;
        let home_stock = resources.depots[destination].stock[kind].load(Ordering::Relaxed);
        raider.position = raider.target;
        assert!(guard_step(&mut raider, &resources, 0.0));
        assert_eq!(
            resources.depots[destination].stock[kind].load(Ordering::Relaxed),
            home_stock + FOOD_SHIPMENT
        );
        assert_eq!(
            resources.plundered[Faction::Blue.index()].load(Ordering::Relaxed),
            FOOD_SHIPMENT
        );
    }

    #[test]
    fn nearby_enemies_do_not_cancel_a_raid_or_its_return() {
        let mut app = App::new();
        app.init_resource::<Metrics>()
            .init_resource::<SimulationFrame>()
            .init_resource::<Coordinators>()
            .add_systems(Update, decide_guards);
        let mut agent = Agent::new(9, Role::Guard);
        agent.job = Job::Raider;
        agent.stage = GUARD_RAID;
        agent.set_target(DEPOTS[1]);
        let target = agent.target;
        let perception = Perception {
            threat: Some(Target {
                entity: Entity::from_raw_u32(1).unwrap(),
                position: agent.position,
            }),
            sighting: None,
            defense: None,
        };
        let entity = app
            .world_mut()
            .spawn((
                agent,
                Health::new(Role::Guard),
                perception,
                GuardAction {
                    state: BehaviorState::Running,
                },
            ))
            .id();
        app.update();
        let agent = app.world().get::<Agent>(entity).unwrap();
        assert_eq!(agent.stage, GUARD_RAID);
        assert_eq!(agent.target, target);
    }

    #[test]
    fn nearby_raid_alert_sends_guards_to_defend_their_own_depot() {
        let mut app = App::new();
        app.init_resource::<SpatialGrid>()
            .init_resource::<Resources>()
            .init_resource::<Coordinators>()
            .init_resource::<Metrics>()
            .init_resource::<SimulationFrame>()
            .add_systems(Update, (rebuild_grid, sense_guards, decide_guards).chain());
        app.world_mut().resource_mut::<Coordinators>().0[0].hostile = true;
        app.world_mut().resource_mut::<Coordinators>().0[1].hostile = true;
        app.world_mut().resource_mut::<Metrics>().frame = 2;
        app.world_mut().resource_mut::<SimulationFrame>().0 = 2;
        app.world().resource::<Resources>().depots[0]
            .alert_until
            .store(100, Ordering::Relaxed);
        app.world().resource::<Resources>().depots[1]
            .alert_until
            .store(100, Ordering::Relaxed);
        let mut guard = Agent::new(8, Role::Guard);
        guard.job = Job::Guard;
        guard.position = DEPOTS[0] + Vec2::new(80.0, 0.0);
        let entity = app
            .world_mut()
            .spawn((
                guard,
                Health::new(Role::Guard),
                Perception::default(),
                GuardAction {
                    state: BehaviorState::Running,
                },
                BlueFaction,
                ShardA,
            ))
            .id();
        let mut red_guard = Agent::new(38, Role::Guard);
        red_guard.job = Job::Guard;
        red_guard.position = DEPOTS[1] + Vec2::new(-80.0, 0.0);
        let red_entity = app
            .world_mut()
            .spawn((
                red_guard,
                Health::new(Role::Guard),
                Perception::default(),
                GuardAction {
                    state: BehaviorState::Running,
                },
                RedFaction,
                ShardA,
            ))
            .id();
        app.update();
        let guard = app.world().get::<Agent>(entity).unwrap();
        assert_eq!(guard.stage, GUARD_INVESTIGATE);
        assert_eq!(guard.focus, DEPOTS[0]);
        assert!(guard.target.distance(DEPOTS[0]) < 18.0);
        let red_guard = app.world().get::<Agent>(red_entity).unwrap();
        assert_eq!(red_guard.stage, GUARD_INVESTIGATE);
        assert_eq!(red_guard.focus, DEPOTS[1]);
        assert!(red_guard.target.distance(DEPOTS[1]) < 18.0);
    }

    #[test]
    fn an_incoming_raider_raises_an_alert_only_for_the_target_depot() {
        let resources = Resources::default();
        resources.tick.store(21, Ordering::Relaxed);
        let mut raider = Agent::new(9, Role::Guard);
        raider.job = Job::Raider;
        raider.stage = GUARD_RAID;
        raider.position = DEPOTS[1] + Vec2::new(-70.0, 0.0);
        raider.set_target(DEPOTS[1]);
        guard_step(&mut raider, &resources, 0.0);
        assert!(resources.depots[1].alert_until.load(Ordering::Relaxed) > 21);
        assert_eq!(resources.depots[0].alert_until.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn recon_reports_enemy_positions_without_attacking_during_neutrality() {
        let mut app = App::new();
        app.init_resource::<SpatialGrid>()
            .init_resource::<Resources>()
            .init_resource::<Coordinators>()
            .init_resource::<Metrics>()
            .init_resource::<SimulationFrame>()
            .add_systems(Update, (rebuild_grid, sense_guards).chain());
        let mut scout = Agent::new(9, Role::Guard);
        scout.job = Job::Recon;
        scout.position = Vec2::ZERO;
        let scout_id = app
            .world_mut()
            .spawn((
                scout,
                Health::new(Role::Guard),
                Perception::default(),
                GuardAction {
                    state: BehaviorState::Running,
                },
                BlueFaction,
                ShardA,
            ))
            .id();
        let mut enemy = Agent::new(10, Role::Worker);
        enemy.position = Vec2::new(0.5, 0.0);
        app.world_mut().spawn((
            enemy,
            Health::new(Role::Worker),
            WorkerAction {
                state: BehaviorState::Running,
            },
            RedFaction,
            ShardA,
        ));
        app.world_mut().resource_mut::<Metrics>().frame = 9 % DECISION_INTERVAL;
        app.world_mut().resource_mut::<SimulationFrame>().0 = 9 % DECISION_INTERVAL;
        app.update();
        let resources = app.world().resource::<Resources>();
        assert_eq!(
            resources.recon_reports[Faction::Blue.index()].load(Ordering::Relaxed),
            1
        );
        assert!(resources.recon_target(Faction::Blue, 3).is_some());
        assert!(app
            .world()
            .get::<Perception>(scout_id)
            .unwrap()
            .threat
            .is_none());
    }
}
