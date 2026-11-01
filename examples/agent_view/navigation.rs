//! Continuous local navigation around the same buildings that the scene renders.
use super::*;

const CLEARANCE: f32 = 0.35;
const LOOKAHEAD: f32 = 10.0;
#[derive(Clone, Copy)]
struct Obstacle {
    min: Vec2,
    max: Vec2,
    ellipse: bool,
}

impl Obstacle {
    fn around(center: Vec2, half: f32) -> Self {
        Self {
            min: center - Vec2::splat(half + CLEARANCE),
            max: center + Vec2::splat(half + CLEARANCE),
            ellipse: false,
        }
    }
    fn contains(self, p: Vec2) -> bool {
        if self.ellipse {
            let center = (self.min + self.max) * 0.5;
            let radius = (self.max - self.min) * 0.5;
            return ((p - center) / radius).length_squared() < 1.0;
        }
        p.x > self.min.x && p.x < self.max.x && p.y > self.min.y && p.y < self.max.y
    }
    fn intersection(self, from: Vec2, to: Vec2) -> Option<f32> {
        // Agents caught inside a newly completed building may leave it.
        if self.contains(from) {
            return None;
        }
        if self.ellipse {
            let center = (self.min + self.max) * 0.5;
            let radius = (self.max - self.min) * 0.5;
            let origin = (from - center) / radius;
            let delta = (to - from) / radius;
            let a = delta.length_squared();
            if a < 1e-12 {
                return None;
            }
            let b = 2.0 * origin.dot(delta);
            let c = origin.length_squared() - 1.0;
            let discriminant = b * b - 4.0 * a * c;
            if discriminant < 0.0 {
                return None;
            }
            let enter = (-b - discriminant.sqrt()) / (2.0 * a);
            return (0.0..=1.0).contains(&enter).then_some(enter);
        }
        let delta = to - from;
        let mut enter = 0.0_f32;
        let mut exit = 1.0_f32;
        for (p, d, lo, hi) in [
            (from.x, delta.x, self.min.x, self.max.x),
            (from.y, delta.y, self.min.y, self.max.y),
        ] {
            if d.abs() < 1e-6 {
                if p <= lo || p >= hi {
                    return None;
                }
            } else {
                let a = (lo - p) / d;
                let b = (hi - p) / d;
                enter = enter.max(a.min(b));
                exit = exit.min(a.max(b));
                if enter > exit {
                    return None;
                }
            }
        }
        (exit >= 0.0 && enter <= 1.0).then_some(enter.max(0.0))
    }
}

#[derive(Resource)]
pub(crate) struct Navigation {
    counts: [[u32; BUILDING_COUNT]; 4],
    obstacles: Vec<Obstacle>,
    cells: Vec<Vec<usize>>,
}

impl Default for Navigation {
    fn default() -> Self {
        Self {
            counts: [[u32::MAX; BUILDING_COUNT]; 4],
            obstacles: Vec::new(),
            cells: (0..CELLS * CELLS).map(|_| Vec::new()).collect(),
        }
    }
}

impl Navigation {
    fn insert(&mut self, obstacle: Obstacle) {
        let id = self.obstacles.len();
        self.obstacles.push(obstacle);
        let min_x = SpatialGrid::coordinate(obstacle.min.x);
        let max_x = SpatialGrid::coordinate(obstacle.max.x);
        let min_z = SpatialGrid::coordinate(obstacle.min.y);
        let max_z = SpatialGrid::coordinate(obstacle.max.y);
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                self.cells[z * CELLS + x].push(id);
            }
        }
    }

    fn refresh(&mut self, resources: &Resources) {
        let counts: [[u32; BUILDING_COUNT]; 4] = std::array::from_fn(|depot| {
            std::array::from_fn(|kind| resources.building_level(depot, kind))
        });
        if counts == self.counts {
            return;
        }
        self.counts = counts;
        self.obstacles.clear();
        for cell in &mut self.cells {
            cell.clear();
        }
        for (min, max) in LAKES {
            self.insert(Obstacle {
                min: min - Vec2::splat(CLEARANCE),
                max: max + Vec2::splat(CLEARANCE),
                ellipse: true,
            });
        }
        for (depot, position) in DEPOTS.iter().copied().enumerate() {
            self.insert(Obstacle::around(position, 6.5));
            for kind in 0..BUILDING_COUNT {
                for index in 0..counts[depot][kind] {
                    self.insert(Obstacle::around(
                        building_position(depot, kind, index),
                        1.25,
                    ));
                }
            }
        }
    }

    fn hit(&self, from: Vec2, to: Vec2) -> Option<(f32, Obstacle)> {
        let min_x = SpatialGrid::coordinate(from.x.min(to.x));
        let max_x = SpatialGrid::coordinate(from.x.max(to.x));
        let min_z = SpatialGrid::coordinate(from.y.min(to.y));
        let max_z = SpatialGrid::coordinate(from.y.max(to.y));
        let mut best: Option<(f32, Obstacle)> = None;
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                for &index in &self.cells[z * CELLS + x] {
                    let obstacle = self.obstacles[index];
                    if let Some(t) = obstacle.intersection(from, to) {
                        if best.is_none_or(|(distance, _)| t < distance) {
                            best = Some((t, obstacle));
                        }
                    }
                }
            }
        }
        best
    }

    fn goal_outside(&self, from: Vec2, target: Vec2) -> Vec2 {
        let index = SpatialGrid::index(target);
        let Some(obstacle) = self.cells[index]
            .iter()
            .map(|&i| self.obstacles[i])
            .find(|o| o.contains(target))
        else {
            return target;
        };
        let direction = (from - target).try_normalize().unwrap_or(Vec2::X);
        let tx = if direction.x > 0.0 {
            (obstacle.max.x - target.x) / direction.x
        } else if direction.x < 0.0 {
            (obstacle.min.x - target.x) / direction.x
        } else {
            f32::INFINITY
        };
        let tz = if direction.y > 0.0 {
            (obstacle.max.y - target.y) / direction.y
        } else if direction.y < 0.0 {
            (obstacle.min.y - target.y) / direction.y
        } else {
            f32::INFINITY
        };
        target + direction * (tx.min(tz) + 0.15)
    }

    fn escape(&self, position: Vec2) -> Option<Vec2> {
        let obstacle = self.cells[SpatialGrid::index(position)]
            .iter()
            .map(|&i| self.obstacles[i])
            .find(|o| o.contains(position))?;
        [
            Vec2::new(obstacle.min.x - 0.2, position.y),
            Vec2::new(obstacle.max.x + 0.2, position.y),
            Vec2::new(position.x, obstacle.min.y - 0.2),
            Vec2::new(position.x, obstacle.max.y + 0.2),
        ]
        .into_iter()
        .min_by(|a, b| {
            position
                .distance_squared(*a)
                .total_cmp(&position.distance_squared(*b))
        })
    }

    fn waypoint(&self, from: Vec2, target: Vec2, agent_id: u32) -> Vec2 {
        let delta = target - from;
        let end = from + delta.clamp_length_max(LOOKAHEAD);
        let nearby_lake = || {
            self.obstacles
                .iter()
                .take(LAKES.len())
                .filter_map(|&lake| {
                    let center = (lake.min + lake.max) * 0.5;
                    let radius = (lake.max - lake.min) * 0.5 + Vec2::splat(LOOKAHEAD);
                    let offset = (from - center).abs();
                    (offset.x <= radius.x && offset.y <= radius.y)
                        .then(|| lake.intersection(from, target).map(|t| (t, lake)))
                        .flatten()
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
        };
        let Some((_, obstacle)) = self.hit(from, end).or_else(nearby_lake) else {
            return target;
        };
        // A shared corner funnels thousands of agents into the same point.
        // Keep a stable per-agent clearance and side preference instead.
        let preferred_margin = 0.8 + random01(agent_id.wrapping_add(803)) * 7.0;
        let surface_corners = [
            obstacle.min,
            Vec2::new(obstacle.min.x, obstacle.max.y),
            Vec2::new(obstacle.max.x, obstacle.min.y),
            obstacle.max,
        ];
        for margin in [preferred_margin, 0.6, 0.2] {
            let corners = [
                obstacle.min - Vec2::splat(margin),
                Vec2::new(obstacle.min.x - margin, obstacle.max.y + margin),
                Vec2::new(obstacle.max.x + margin, obstacle.min.y - margin),
                obstacle.max + Vec2::splat(margin),
            ];
            if let Some((_, point)) = corners
                .into_iter()
                .enumerate()
                .filter(|(index, p)| {
                    let outside_x = if *index < 2 {
                        from.x < obstacle.min.x
                    } else {
                        from.x > obstacle.max.x
                    };
                    let outside_y = if *index % 2 == 0 {
                        from.y < obstacle.min.y
                    } else {
                        from.y > obstacle.max.y
                    };
                    let reached_corner = (obstacle.ellipse || (outside_x && outside_y))
                        && from.distance(surface_corners[*index])
                            < (preferred_margin + 0.5) * std::f32::consts::SQRT_2;
                    !reached_corner
                        && from.distance_squared(*p) > 0.09
                        && self.hit(from, *p).is_none()
                })
                .min_by(|(a_index, a), (b_index, b)| {
                    let score = |index: usize, point: Vec2| {
                        from.distance(point)
                            + point.distance(target)
                            + random01(agent_id ^ (index as u32).wrapping_mul(0x9e3779b9)) * 5.0
                    };
                    score(*a_index, *a).total_cmp(&score(*b_index, *b))
                })
            {
                return point;
            }
        }
        from
    }
}

pub(crate) fn refresh_navigation(mut navigation: ResMut<Navigation>, resources: Res<Resources>) {
    navigation.refresh(&resources);
}

fn separation(grid: &SpatialGrid, entity: Entity, agent: &Agent) -> Vec2 {
    let min_x = SpatialGrid::coordinate(agent.position.x - 1.0);
    let max_x = SpatialGrid::coordinate(agent.position.x + 1.0);
    let min_z = SpatialGrid::coordinate(agent.position.y - 1.0);
    let max_z = SpatialGrid::coordinate(agent.position.y + 1.0);
    let mut force = Vec2::ZERO;
    let mut checked = 0;
    for z in min_z..=max_z {
        for x in min_x..=max_x {
            let cell = z * CELLS + x;
            for bucket in [0, 1, 4, 5, 2, 3, 6, 7] {
                let entries = &grid.buckets[bucket][cell];
                if entries.is_empty() {
                    continue;
                }
                let start =
                    hash(agent.id.wrapping_add((z * CELLS + x) as u32)) as usize % entries.len();
                for offset in 0..entries.len().min(8) {
                    let other = entries[(start + offset) % entries.len()];
                    if other.entity == entity {
                        continue;
                    }
                    checked += 1;
                    let delta = agent.position - other.position;
                    let d2 = delta.length_squared();
                    if d2 < 1.0 {
                        let fallback = if entity.to_bits() < other.entity.to_bits() {
                            Vec2::X
                        } else {
                            -Vec2::X
                        };
                        force += delta.try_normalize().unwrap_or(fallback) * (1.0 - d2.sqrt());
                    }
                    if checked >= 48 {
                        return force.clamp_length_max(1.0);
                    }
                }
            }
        }
    }
    force.clamp_length_max(1.0)
}

// The index is a snapshot from the beginning of the update. Limiting each
// approaching agent to half the sampled gap prevents a sampled pair from
// passing through one another when both advance in parallel.
fn crowd_limit(
    grid: &SpatialGrid,
    entity: Entity,
    agent: &Agent,
    direction: Vec2,
    frame: usize,
) -> f32 {
    let radius = 1.5;
    let min_x = SpatialGrid::coordinate(agent.position.x - radius);
    let max_x = SpatialGrid::coordinate(agent.position.x + radius);
    let min_z = SpatialGrid::coordinate(agent.position.y - radius);
    let max_z = SpatialGrid::coordinate(agent.position.y + radius);
    let mut limit = f32::INFINITY;
    let mut checked = 0;
    for z in min_z..=max_z {
        for x in min_x..=max_x {
            let first = hash(agent.id.wrapping_add(frame as u32)) as usize % 8;
            for offset_bucket in 0..8 {
                let bucket = &grid.buckets[(first + offset_bucket) % 8];
                let entries = &bucket[z * CELLS + x];
                if entries.is_empty() {
                    continue;
                }
                let start = hash(
                    agent.id
                        ^ (x as u32).wrapping_mul(17)
                        ^ (z as u32).wrapping_mul(31)
                        ^ frame as u32,
                ) as usize
                    % entries.len();
                for offset in 0..entries.len().min(4) {
                    let other = entries[(start + offset) % entries.len()];
                    if other.entity == entity {
                        continue;
                    }
                    checked += 1;
                    let delta = agent.position - other.position;
                    let distance_squared = delta.length_squared();
                    if distance_squared >= 0.6 * 0.6
                        && distance_squared < radius * radius
                        && direction.dot(delta) < 0.0
                    {
                        let distance = distance_squared.sqrt();
                        limit = limit.min(((distance - 0.6) * 0.5).max(0.0));
                    }
                    if checked >= 32 {
                        return limit;
                    }
                }
            }
        }
    }
    limit
}

pub(crate) fn route(
    navigation: Res<Navigation>,
    grid: Res<SpatialGrid>,
    frame: Res<SimulationFrame>,
    config: Option<Res<Config>>,
    time: Option<Res<Time<Fixed>>>,
    mut agents: Query<(Entity, &mut Agent, &Health)>,
) {
    let look_step = (config.as_ref().map_or(1.0, |c| c.speed)
        * time
            .as_ref()
            .map_or(0.05, |t| t.delta_secs().clamp(0.0, 0.05))
        * 1.7)
        .clamp(0.01, LOOKAHEAD);
    agents
        .par_iter_mut()
        .for_each(|(entity, mut agent, health)| {
            if !health.alive() {
                return;
            }
            let goal = navigation.goal_outside(agent.position, agent.movement_target());
            if agent.personal_active {
                agent.personal_target = goal;
            } else {
                agent.target = goal;
            }
            let from_cell = SpatialGrid::index(agent.position);
            let goal_cell = SpatialGrid::index(goal);
            let escape = navigation.escape(agent.position);
            let waypoint = if let Some(escape) = escape {
                escape
            } else if !agent.nav_direct
                && agent.waypoint.is_some_and(|p| {
                    agent.position.distance_squared(p) > 0.0025
                        && navigation.hit(agent.position, p).is_none()
                })
            {
                agent.waypoint.unwrap()
            } else if agent.nav_direct
                && agent.nav_from == from_cell
                && agent.nav_goal == goal_cell
                && agent.movement_limit > 0.01
            {
                goal
            } else {
                navigation.waypoint(agent.position, goal, agent.id)
            };
            agent.nav_from = from_cell;
            agent.nav_goal = goal_cell;
            agent.nav_direct = waypoint == goal;
            agent.waypoint = Some(waypoint);
            agent.heading_update = on_schedule(&agent, frame.0);
            if agent.heading_update {
                agent.avoidance = separation(&grid, entity, &agent);
            }
            if escape.is_some() {
                agent.avoidance = Vec2::ZERO;
            }
            let mut direction = if agent.nav_direct && agent.avoidance == Vec2::ZERO {
                (goal - agent.position).normalize_or_zero()
            } else {
                ((waypoint - agent.position).normalize_or_zero() + agent.avoidance * 3.0)
                    .normalize_or_zero()
            };
            let mut hit = navigation.hit(agent.position, agent.position + direction * look_step);
            if hit.is_some() && agent.avoidance != Vec2::ZERO {
                let direct = (waypoint - agent.position).normalize_or_zero();
                let direct_hit =
                    navigation.hit(agent.position, agent.position + direct * look_step);
                if direct_hit.map_or(1.0, |(t, _)| t) > hit.map_or(1.0, |(t, _)| t) {
                    agent.avoidance = Vec2::ZERO;
                    direction = direct;
                    hit = direct_hit;
                }
            }
            agent.movement_limit =
                hit.map_or(f32::INFINITY, |(t, _)| (look_step * t - 0.001).max(0.0));
            agent.crowd_budget = crowd_limit(&grid, entity, &agent, direction, frame.0);
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lakes_do_not_cover_initial_agents_or_resource_nodes() {
        let resources = Resources::default();
        let mut nav = Navigation::default();
        nav.refresh(&resources);
        for lake in nav.obstacles.iter().take(LAKES.len()) {
            assert!(resources
                .nodes
                .iter()
                .all(|node| !lake.contains(node.position)));
            for id in 0..500_000 {
                assert!(!lake.contains(Agent::new(id, role_for(id)).position));
            }
        }
    }
    #[test]
    fn lake_blocks_water_but_allows_dry_corners_and_routes_around_it() {
        let mut nav = Navigation::default();
        nav.refresh(&Resources::default());
        let (min, max) = LAKES[0];
        let center = (min + max) * 0.5;
        assert!(nav
            .hit(center - Vec2::X * 40.0, center + Vec2::X * 40.0)
            .is_some());
        assert!(nav
            .hit(min + Vec2::splat(1.0), min + Vec2::splat(2.0))
            .is_none());
        for id in 0..8 {
            let mut agent = Agent::new(id, Role::Worker);
            agent.position = center - Vec2::X * 40.0;
            agent.set_target(center + Vec2::X * 40.0);
            let mut arrived = false;
            for _ in 0..2000 {
                let goal = agent.movement_target();
                let waypoint = if !agent.nav_direct
                    && agent.waypoint.is_some_and(|p| {
                        agent.position.distance_squared(p) > 0.0025
                            && nav.hit(agent.position, p).is_none()
                    }) {
                    agent.waypoint.unwrap()
                } else {
                    nav.waypoint(agent.position, goal, agent.id)
                };
                agent.nav_direct = waypoint == goal;
                agent.waypoint = Some(waypoint);
                let direction = (waypoint - agent.position).normalize_or_zero();
                agent.movement_limit = nav
                    .hit(agent.position, agent.position + direction * LOOKAHEAD)
                    .map_or(f32::INFINITY, |(t, _)| (LOOKAHEAD * t - 0.001).max(0.0));
                if agent.advance(0.5, 0.5) {
                    arrived = true;
                    break;
                }
                let point = (agent.position - center) / ((max - min) * 0.5);
                assert!(point.length_squared() >= 1.0, "agent entered water");
            }
            assert!(arrived, "agent {id} got stuck at {:?}", agent.position);
        }
    }
    #[test]
    fn routes_around_a_building_and_stops_before_its_edges() {
        let mut nav = Navigation::default();
        nav.refresh(&Resources::default());
        let center = DEPOTS[0];
        let from = center + Vec2::new(-10.0, 0.0);
        let target = center + Vec2::new(10.0, 0.0);
        assert!(nav.hit(from, target).is_some());
        let waypoint = nav.waypoint(from, target, 0);
        assert_ne!(waypoint, target);
        assert!(nav.hit(from, waypoint).is_none());
        assert!(!Obstacle::around(center, 6.5).contains(nav.goal_outside(from, center)));
    }
    #[test]
    fn agents_do_not_all_route_through_the_same_corner() {
        let mut nav = Navigation::default();
        nav.refresh(&Resources::default());
        let from = DEPOTS[0] + Vec2::new(-10.0, 0.0);
        let target = DEPOTS[0] + Vec2::new(10.0, 0.0);
        let mut cells = std::collections::HashSet::new();
        for id in 0..100 {
            let p = nav.waypoint(from, target, id);
            assert!(nav.hit(from, p).is_none());
            cells.insert(((p.x / 2.0).floor() as i32, (p.y / 2.0).floor() as i32));
        }
        assert!(
            cells.len() >= 6,
            "obstacle detours should not converge on one corner"
        );
    }
    #[test]
    fn buildings_have_distinct_spaced_positions() {
        let mut points = Vec::new();
        for index in 0..30 {
            for kind in 0..4 {
                points.push(building_position(0, kind, index));
            }
        }
        for (i, a) in points.iter().enumerate() {
            for b in &points[i + 1..] {
                assert!(a.distance(*b) >= 3.79);
            }
        }
    }

    #[test]
    fn depot_service_ring_starts_clear_of_initial_buildings() {
        let mut nav = Navigation::default();
        nav.refresh(&Resources::default());
        for id in 0..1000 {
            let agent = Agent::new(id, Role::Worker);
            let point = depot_service_point(0, &agent);
            assert_eq!(nav.goal_outside(DEPOTS[0], point), point);
        }
    }

    #[test]
    fn approaching_agents_are_limited_to_half_their_gap() {
        let mut grid = SpatialGrid::default();
        let me = Entity::from_raw_u32(0).unwrap();
        let other = Entity::from_raw_u32(1).unwrap();
        let mut agent = Agent::new(0, Role::Worker);
        agent.position = Vec2::ZERO;
        grid.buckets[0][SpatialGrid::index(Vec2::X)].push(Target {
            entity: other,
            position: Vec2::X,
        });
        assert!((crowd_limit(&grid, me, &agent, Vec2::X, 0) - 0.2).abs() < 0.001);
        assert!(crowd_limit(&grid, me, &agent, -Vec2::X, 0).is_infinite());
    }

    #[test]
    fn an_agent_can_travel_around_a_depot_without_entering_it() {
        let mut nav = Navigation::default();
        nav.refresh(&Resources::default());
        let depot = DEPOTS[0];
        let body = Obstacle::around(depot, 6.5);
        for id in 0..32 {
            let mut agent = Agent::new(id, Role::Worker);
            agent.position = depot + Vec2::new(-12.0, 0.0);
            agent.set_target(depot + Vec2::new(12.0, 0.0));
            let mut arrived = false;
            for _ in 0..2000 {
                let goal = agent.movement_target();
                let waypoint = if !agent.nav_direct
                    && agent.waypoint.is_some_and(|p| {
                        agent.position.distance_squared(p) > 0.0025
                            && nav.hit(agent.position, p).is_none()
                    }) {
                    agent.waypoint.unwrap()
                } else {
                    nav.waypoint(agent.position, goal, agent.id)
                };
                agent.nav_direct = waypoint == goal;
                agent.waypoint = Some(waypoint);
                let direction = (waypoint - agent.position).normalize_or_zero();
                agent.movement_limit = nav
                    .hit(agent.position, agent.position + direction * LOOKAHEAD)
                    .map_or(f32::INFINITY, |(t, _)| (LOOKAHEAD * t - 0.001).max(0.0));
                if agent.advance(0.2, 0.5) {
                    arrived = true;
                    break;
                }
                assert!(!body.contains(agent.position));
            }
            assert!(
                arrived,
                "agent {id} did not get around depot: {:?}",
                agent.position
            );
        }
    }
}
