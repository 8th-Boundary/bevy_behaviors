# bevy_behaviors v1 Spec

## Summary

`bevy_behaviors` is a Bevy crate for orchestrating **entity-owned plans** made of **phases** and **behaviors**.

User code defines:
- behavior components
- behavior systems
- optional custom field codecs
- plans via a builder or direct construction

The crate provides:
- a `Behavior` trait
- a derive macro for `Behavior`
- a compact `Plan` component
- phase/behavior orchestration
- state-based and composition-based activation policies
- packed behavior byte storage for baked plans
- alignment/padding helpers
- batched behavior state-change reporting
- runtime systems for plan/phase progression

The crate does **not** provide:
- save file format
- storage versioning/migrations
- stable persistence ids
- reflection-heavy runtime logic
- automatic behavior logic execution

This crate is **runtime-first** and **hot-path-conscious**.

---

## Scope

### In scope
- Plan/Phase/Behavior orchestration
- Packed behavior payload storage
- Builder/bake API
- Alignment/padding helpers
- `Behavior` trait
- `Behavior` derive macro
- Batched behavior transition reporting

### Out of scope
- Save file formats
- Migrations/versioning
- Stable persistence ids
- Reflection-based runtime
- Ticking behavior logic for the user

---

## Core Rules

1. `BehaviorState` lives only on the live behavior component.
2. `Plan.data` is bake/init storage, not hot mutable runtime storage.
3. Runtime uses batched behavior state transitions, not phase-wide polling.
4. Two activation policies only: `StateBased` and `CompositionBased`.
5. Runtime uses `TypeId`, not persistence-safe ids.
6. Save/version/migration is out of scope for this crate.

---

## Activation Policies

```rust
#[repr(u8)]
pub enum BehaviorPolicy {
    StateBased = 0,
    CompositionBased = 1,
}
```

### StateBased
The behavior component stays on the entity.

Activation/deactivation is controlled through `BehaviorState` on the component.

**Pros**
- no archetype churn
- simple runtime
- strong ECS concurrency

**Cons**
- user behavior systems still iterate over inactive components

### CompositionBased
The behavior component is inserted on phase enter and removed on phase exit.

**Pros**
- only active behaviors exist as components
- no inactive iteration tax

**Cons**
- archetype churn
- phase transitions cost more

---

## Behavior Lifecycle

```rust
#[repr(u8)]
pub enum BehaviorState {
    Inactive = 0,
    Start = 1,
    Running = 2,
    Success = 3,
    Cancelled = 4,
    Error = 5,
}
```

`BehaviorState` is authoritative only on the live behavior component.

Do **not** duplicate it in `BehaviorEntry`.

---

## Phase Lifecycle

```rust
#[repr(u8)]
pub enum PhaseStatus {
    Inactive = 0,
    Start = 1,
    Running = 2,
    Success = 3,
    Cancelled = 4,
    Error = 5,
}
```

```rust
pub struct PhaseState {
    pub index: u32,
    pub started_tick: u32,
    pub status: PhaseStatus,
}
```

`PhaseState` is only the **current phase cursor + lifecycle**.
It is not the static phase definition.

---

## Optional Phase Progress

```rust
pub struct PhaseProgress {
    pub total: u16,
    pub running: u16,
    pub success: u16,
    pub cancelled: u16,
    pub error: u16,
}
```

Use this only for incremental bookkeeping from batched transitions.
It is separate from `PhaseState`.

- `PhaseState` answers: **what phase are we in, and what lifecycle state is it in?**
- `PhaseProgress` answers: **how many behaviors in the current phase are running or terminal?**

---

## Static Phase Definition

```rust
pub struct Phase {
    pub start: u32,
    pub end: u32,
}
```

`behaviors[start..end]` belong to this phase.

Phases must reference contiguous ranges.

---

## BehaviorEntry

```rust
use core::any::TypeId;

pub struct BehaviorEntry {
    pub type_id: TypeId,
    pub offset: u32,
    pub len: u32,
}
```

`BehaviorEntry` is tiny metadata only.

It does **not** contain:
- `BehaviorState`
- policy

Policy is type-level on the `Behavior` trait.

---

## Plan

```rust
use bevy::prelude::*;
use smallvec::SmallVec;

#[derive(Component)]
pub struct Plan {
    pub state: PlanState,
    pub current: PhaseState,
    pub progress: PhaseProgress, // optional but recommended
    pub phases: SmallVec<[Phase; 4]>,
    pub behaviors: SmallVec<[BehaviorEntry; 16]>,
    pub data: Vec<u8>, // or SmallVec<[u8; N]>, benchmark-driven
}
```

```rust
#[repr(u8)]
pub enum PlanState {
    Inactive = 0,
    Start = 1,
    Running = 2,
    Success = 3,
    Cancelled = 4,
    Error = 5,
}
```

The entity identity is the plan instance identity.
No separate `PlanId` is required.

---

## Behavior Trait

```rust
use bevy::prelude::*;

pub trait Behavior: Component + Send + Sync + 'static {
    const POLICY: BehaviorPolicy;
    const ALIGN: usize;

    fn encode_len(&self) -> usize;
    fn encode(&self, out: &mut [u8]);
    fn decode(bytes: &[u8]) -> Self
    where
        Self: Sized;

    fn state(&self) -> BehaviorState;
    fn set_state(&mut self, state: BehaviorState);
}
```

### Notes
- `POLICY` is type-level and `const`
- `ALIGN` is type-level and `const`
- `encode_len` supports fixed-size and dynamic-size payloads
- `encode`/`decode` operate on packed `Plan.data` bytes
- `state`/`set_state` provide access to the authoritative lifecycle state

---

## Field Codec Trait

```rust
pub trait BehaviorFieldCodec: Sized {
    fn encode_len(&self) -> usize;
    fn encode(&self, out: &mut [u8]);
    fn decode(bytes: &[u8], cursor: &mut usize) -> Self;
    fn align() -> usize;
}
```

The derive macro relies on field-level codec support.

The crate provides impls for common/core field types.
Users may implement this trait for their own field types.

### Crate-provided codec impls
At minimum, support:
- `bool`
- integer primitives
- float primitives
- `BehaviorState`
- `Entity` (runtime-only meaning)
- `Option<T>` where `T: BehaviorFieldCodec`
- arrays of supported field types
- common Bevy math types such as `Vec2`, `Vec3`, `Vec4`, `Quat`
- `String`
- `Vec<T>` where `T: BehaviorFieldCodec`
- potentially `SmallVec<T>` and `HashMap<K, V>` later if benchmarked and justified

---

## Derive Macro Contract

```rust
#[derive(Component, Behavior)]
#[behavior_policy = "state_based"]
pub struct MoveBehavior {
    #[behavior_state]
    pub state: BehaviorState,
    pub target: Vec3,
    pub speed: f32,
}
```

The macro generates:
- `const POLICY`
- `const ALIGN`
- `encode_len`
- `encode`
- `decode`
- `state`
- `set_state`

### Rules
- exactly one `#[behavior_state]` field
- encoded fields must implement `BehaviorFieldCodec`
- manual impl is always allowed for custom packing

---

## Packed Data Rules

`Plan.data` stores baked behavior payload bytes contiguously.
Each `BehaviorEntry` points to a slice of `Plan.data`.

Example:

```rust
let bytes = &plan.data[entry.offset as usize .. (entry.offset + entry.len) as usize];
```

### Important
- `Plan.data` is bake/init storage
- it is written rarely
- do not treat it as hot mutable runtime state
- live runtime state belongs on the behavior component

---

## Alignment Helpers

```rust
pub fn align_up(value: usize, align: usize) -> usize;
pub fn padding_for(offset: usize, align: usize) -> usize;
```

```rust
pub fn push_aligned_bytes(
    data: &mut Vec<u8>,
    bytes: &[u8],
    align: usize,
) -> (u32, u32);
```

### Guarantees
- payload starts at an offset satisfying `ALIGN`
- padding is inserted deterministically
- alignment/padding is part of v1

---

## Builder / Bake API

```rust
pub struct PlanBuilder {
    // internal mutable authoring state
}
```

```rust
impl PlanBuilder {
    pub fn new() -> Self;
    pub fn with_phase_capacity(self, n: usize) -> Self;
    pub fn with_behavior_capacity(self, n: usize) -> Self;
    pub fn with_data_capacity(self, n: usize) -> Self;

    pub fn begin_phase(&mut self);
    pub fn push_behavior<T: Behavior>(&mut self, behavior: &T);
    pub fn end_phase(&mut self);

    pub fn build(self) -> Plan;
}
```

### Bake requirements
- phases become contiguous behavior ranges
- behavior payloads are encoded and packed into `Plan.data`
- offsets/lengths are recorded in `BehaviorEntry`
- alignment is honored
- no unnecessary runtime indirection

---

## Runtime Transition Batching

```rust
use core::any::TypeId;
use bevy::prelude::Entity;

pub struct BehaviorTransition {
    pub entity: Entity,
    pub type_id: TypeId,
    pub from: BehaviorState,
    pub to: BehaviorState,
}
```

Behavior systems emit a transition only when state actually changes.

They should use `Local<Vec<BehaviorTransition>>` and flush later.
The orchestration system consumes the batch and updates `Plan.current` and `Plan.progress`.

---

## Runtime Flow

### Phase enter
For each `BehaviorEntry` in the current phase:
- decode payload bytes
- if `POLICY == StateBased`:
  - ensure component exists
  - initialize/update component from bytes
  - set behavior state to `Start` or `Running`
- if `POLICY == CompositionBased`:
  - decode and insert component

### Tick
- user systems tick behavior components normally
- when state changes, they emit `BehaviorTransition`

### Transition consume
- plan runtime consumes batched transitions
- update `PhaseProgress` counters
- when completion rule is met, mark the phase terminal and advance

### Phase exit
- if `POLICY == StateBased`: set behavior state to `Inactive`
- if `POLICY == CompositionBased`: remove component

---

## Completion Rules

```rust
#[repr(u8)]
pub enum PhaseCompletion {
    AllSuccess = 0,
    AnySuccess = 1,
    AllTerminal = 2,
    Manual = 3,
}
```

### Recommended v1 behavior
- `AllSuccess`: complete when `success == total`
- `AnySuccess`: complete when `success > 0`
- `AllTerminal`: complete when `success + cancelled + error == total`
- `Manual`: user/runtime explicitly advances phase

---

## Plan Utility Methods

```rust
impl Plan {
    pub fn phase(&self, index: usize) -> Option<&Phase>;
    pub fn current_phase(&self) -> Option<&Phase>;
    pub fn behavior(&self, index: usize) -> Option<&BehaviorEntry>;

    pub fn behavior_bytes(&self, index: usize) -> Option<&[u8]>;
    pub fn behavior_bytes_mut(&mut self, index: usize) -> Option<&mut [u8]>;

    pub fn reset_runtime(&mut self);
    pub fn phase_behavior_count(&self, phase_index: usize) -> usize;
}
```

These are DX helpers only.
The data layout remains compact and direct.

---

## Performance Rules

Hard rules for v1:
- no reflection in the runtime path
- no duplicated `BehaviorState` in `BehaviorEntry`
- no external `CompiledPlanHandle` indirection
- no per-frame rewriting of `Plan.data`
- no built-in persistence/versioning logic
- batched transitions preferred over phase-wide polling at scale

---

## What Codex Should Build First

1. Core enums/types:
   - `BehaviorPolicy`
   - `BehaviorState`
   - `PhaseStatus`
   - `PlanState`
   - `Phase`
   - `PhaseState`
   - `PhaseProgress`
   - `BehaviorEntry`
   - `Plan`
2. Alignment helpers
3. `Behavior` trait
4. `BehaviorFieldCodec` + impls for core field types
5. `PlanBuilder`
6. `Plan` utility methods
7. Transition queue/resource types
8. Runtime orchestration systems:
   - plan start
   - phase enter
   - transition consume
   - phase exit / advance
9. Derive macro for `Behavior`
10. Criterion benches:
   - `Vec<u8>` vs `SmallVec<[u8; N]>`
   - builder/bake costs
   - alignment costs
   - state-based vs composition-based
   - transition batching costs

---

## Final Mental Model

- `Plan` = compact orchestration data + packed baked payloads
- `Phase` = contiguous slice into behavior entries
- `BehaviorEntry` = `(TypeId, offset, len)`
- behavior component = authoritative runtime state + actual logic data
- behavior system = user-owned tick logic
- transition batch = behavior state changes only
- orchestration system = consumes transitions and advances plan/phase
