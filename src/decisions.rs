//! Opt-in, event-driven scheduling for expensive agent decisions.
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

use bevy_app::{App, Plugin, PreUpdate};
use bevy_ecs::entity::{Entity, EntityHashMap};
use bevy_ecs::prelude::{ResMut, Resource};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Timer,
    Normal,
    Urgent,
}

#[derive(Clone, Copy)]
struct Ticket {
    generation: u64,
    kind: Kind,
}

const WHEEL_SIZE: usize = 256;

// Dense entity indices are common. Keep a sparse fallback for large gaps and
// simultaneous tickets for different generations of the same entity index.
#[derive(Default)]
struct Tickets {
    dense: Vec<Option<(Entity, Ticket)>>,
    sparse: EntityHashMap<Ticket>,
    len: usize,
}

impl Tickets {
    fn get(&self, entity: &Entity) -> Option<&Ticket> {
        self.dense
            .get(entity.index_u32() as usize)
            .and_then(Option::as_ref)
            .filter(|(stored, _)| stored == entity)
            .map(|(_, ticket)| ticket)
            .or_else(|| self.sparse.get(entity))
    }

    fn get_mut(&mut self, entity: &Entity) -> Option<&mut Ticket> {
        if let Some(Some((stored, ticket))) = self.dense.get_mut(entity.index_u32() as usize) {
            if stored == entity {
                return Some(ticket);
            }
        }
        self.sparse.get_mut(entity)
    }

    fn insert(&mut self, entity: Entity, ticket: Ticket) {
        if let Some(existing) = self.get_mut(&entity) {
            *existing = ticket;
            return;
        }
        let index = entity.index_u32() as usize;
        if index < self.dense.len().saturating_mul(2).saturating_add(1024) && index < 16_000_000 {
            if index >= self.dense.len() {
                self.dense.resize(index + 1, None);
            }
            if self.dense[index].is_none() {
                self.dense[index] = Some((entity, ticket));
                self.len += 1;
                return;
            }
        }
        self.sparse.insert(entity, ticket);
        self.len += 1;
    }

    fn remove(&mut self, entity: &Entity) -> bool {
        if let Some(slot) = self.dense.get_mut(entity.index_u32() as usize) {
            if slot.as_ref().is_some_and(|(stored, _)| stored == entity) {
                *slot = None;
                self.len -= 1;
                return true;
            }
        }
        if self.sparse.remove(entity).is_some() {
            self.len -= 1;
            return true;
        }
        false
    }
}

/// Deduplicated decision wakeups. A wakeup is a request to reconsider a
/// decision; it does not interrupt a running behavior or advance a plan.
///
/// Register [`DecisionSchedulingPlugin`] to advance the clock once per app
/// update. Consumers may drain urgent wakeups independently of a normal budget.
/// Entity removal is not observed automatically: ignore missing entities or call
/// [`Self::cancel`] when removing an agent.
#[derive(Resource)]
pub struct DecisionQueue {
    tick: u64,
    generation: u64,
    tickets: Tickets,
    wheel: [Vec<(u64, Entity)>; WHEEL_SIZE],
    overflow: BinaryHeap<Reverse<(u64, u64, Entity)>>,
    normal: VecDeque<(u64, Entity)>,
    urgent: VecDeque<(u64, Entity)>,
}

impl Default for DecisionQueue {
    fn default() -> Self {
        Self {
            tick: 0,
            generation: 0,
            tickets: Tickets::default(),
            wheel: std::array::from_fn(|_| Vec::new()),
            overflow: BinaryHeap::new(),
            normal: VecDeque::new(),
            urgent: VecDeque::new(),
        }
    }
}

impl DecisionQueue {
    /// Current update number. Time advances once per `PreUpdate`.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    fn ticket(&mut self, entity: Entity, kind: Kind) -> u64 {
        self.generation = self
            .generation
            .checked_add(1)
            .expect("decision ticket counter exhausted");
        self.tickets.insert(
            entity,
            Ticket {
                generation: self.generation,
                kind,
            },
        );
        self.generation
    }

    /// Request a normal decision. Repeated wakeups coalesce, and urgent work
    /// remains urgent. An existing timer is replaced with an immediate wakeup.
    pub fn wake(&mut self, entity: Entity) {
        if self
            .tickets
            .get(&entity)
            .is_some_and(|ticket| ticket.kind != Kind::Timer)
        {
            return;
        }
        let generation = self.ticket(entity, Kind::Normal);
        self.normal.push_back((generation, entity));
    }

    /// Request urgent work, promoting any pending normal wakeup or timer.
    pub fn wake_urgent(&mut self, entity: Entity) {
        if self
            .tickets
            .get(&entity)
            .is_some_and(|ticket| ticket.kind == Kind::Urgent)
        {
            return;
        }
        let generation = self.ticket(entity, Kind::Urgent);
        self.urgent.push_back((generation, entity));
    }

    /// Wake after `updates` app updates. Zero schedules immediate normal work.
    /// Replaces an existing timer but never postpones already-ready work.
    pub fn schedule_after(&mut self, entity: Entity, updates: u64) {
        if updates == 0 {
            self.wake(entity);
            return;
        }
        if self
            .tickets
            .get(&entity)
            .is_some_and(|ticket| ticket.kind != Kind::Timer)
        {
            return;
        }
        let due = self.tick.saturating_add(updates);
        let generation = self.ticket(entity, Kind::Timer);
        if due.saturating_sub(self.tick) <= WHEEL_SIZE as u64 {
            self.wheel[(due % WHEEL_SIZE as u64) as usize].push((generation, entity));
        } else {
            self.overflow.push(Reverse((due, generation, entity)));
        }
    }

    /// Distribute initial wakeups across `interval` updates using a stable key.
    /// After processing, call [`Self::schedule_after`] for subsequent wakeups.
    /// `interval` must be nonzero.
    pub fn schedule_staggered(&mut self, entity: Entity, interval: u32, key: u64) {
        assert!(interval != 0, "decision interval must be nonzero");
        let interval = u64::from(interval);
        let remainder = self.tick % interval;
        let target = key % interval;
        let delta = if target > remainder {
            target - remainder
        } else {
            interval - (remainder - target)
        };
        self.schedule_after(entity, delta);
    }

    /// Cancel any pending wakeup. Returns whether there was one.
    pub fn cancel(&mut self, entity: Entity) -> bool {
        self.tickets.remove(&entity)
    }

    /// Discard superseded timer and wakeup records. This can be useful after
    /// cancelling or replacing a large number of long-lived timers.
    pub fn compact(&mut self) {
        let tickets = &self.tickets;
        for bucket in &mut self.wheel {
            bucket.retain(|(generation, entity)| {
                tickets.get(entity).is_some_and(|ticket| {
                    ticket.generation == *generation && ticket.kind == Kind::Timer
                })
            });
        }
        self.overflow.retain(|Reverse((_, generation, entity))| {
            tickets.get(entity).is_some_and(|ticket| {
                ticket.generation == *generation && ticket.kind == Kind::Timer
            })
        });
        self.normal.retain(|(generation, entity)| {
            tickets.get(entity).is_some_and(|ticket| {
                ticket.generation == *generation && ticket.kind == Kind::Normal
            })
        });
        self.urgent.retain(|(generation, entity)| {
            tickets.get(entity).is_some_and(|ticket| {
                ticket.generation == *generation && ticket.kind == Kind::Urgent
            })
        });
    }

    /// Number of entities with a pending wakeup, including future timers.
    pub fn len(&self) -> usize {
        self.tickets.len
    }
    /// Whether there are no pending wakeups.
    pub fn is_empty(&self) -> bool {
        self.tickets.len == 0
    }

    fn pop(
        queue: &mut VecDeque<(u64, Entity)>,
        tickets: &mut Tickets,
        kind: Kind,
    ) -> Option<Entity> {
        while let Some((generation, entity)) = queue.pop_front() {
            if tickets
                .get(&entity)
                .is_some_and(|t| t.generation == generation && t.kind == kind)
            {
                tickets.remove(&entity);
                return Some(entity);
            }
        }
        None
    }

    /// Take the next urgent entity, without consuming normal work.
    pub fn pop_urgent(&mut self) -> Option<Entity> {
        Self::pop(&mut self.urgent, &mut self.tickets, Kind::Urgent)
    }

    /// Take urgent work first, then normal work. Stop after the desired budget.
    pub fn pop_ready(&mut self) -> Option<Entity> {
        self.pop_urgent()
            .or_else(|| Self::pop(&mut self.normal, &mut self.tickets, Kind::Normal))
    }

    fn advance(&mut self) {
        self.tick = self.tick.saturating_add(1);
        while self.overflow.peek().is_some_and(|Reverse((due, _, _))| {
            *due <= self.tick.saturating_add(WHEEL_SIZE as u64 - 1)
        }) {
            let Reverse((due, generation, entity)) = self.overflow.pop().unwrap();
            self.wheel[(due % WHEEL_SIZE as u64) as usize].push((generation, entity));
        }
        let index = (self.tick % WHEEL_SIZE as u64) as usize;
        for (generation, entity) in self.wheel[index].drain(..) {
            if self
                .tickets
                .get(&entity)
                .is_some_and(|t| t.generation == generation && t.kind == Kind::Timer)
            {
                self.tickets.get_mut(&entity).unwrap().kind = Kind::Normal;
                self.normal.push_back((generation, entity));
            }
        }
    }
}

/// Enables [`DecisionQueue`] and advances its clock before `Update`.
#[derive(Default)]
pub struct DecisionSchedulingPlugin;

impl Plugin for DecisionSchedulingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DecisionQueue>()
            .add_systems(PreUpdate, advance_decisions);
    }
}

fn advance_decisions(mut queue: ResMut<DecisionQueue>) {
    queue.advance();
}
