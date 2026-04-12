# bevy_behaviors - spec.md

## Summary

`bevy_behaviors` is a Bevy crate for scheduling component behaviors in ordered phases.
A behavior is a normal ECS component that carries lifecycle state and can be staged, activated, advanced, serialized, and restored.

The crate is intended for:

- cutscenes
- scripted sequences
- NPC and mob logic
- AI agent routines
- staged effects, states, and gameplay transitions

The central idea is simple:

- a plan is an ordered sequence of phases
- a phase is a set of concurrent behaviors
- a behavior can act on the owning entity, another entity, or any world data the user implementation chooses

Plans are usually entity-local. The crate does not require two entities to share the same plan shape.

## Goals

- High runtime throughput
- No repeated serde work on the hot path
- Keep Bevy scheduler concurrency intact
- Make phase composition and validation cheap
- Support save/load without forcing serialization into the runtime loop
- Stay flexible enough for gameplay scripting and AI behavior orchestration

## Non-Goals

This crate does not:

- replace Bevy scheduling
- define AI policy or decision making
- require plan sharing across entities
- require behaviors to be POD
- force a specific targeting model for behavior systems
- own the logic of what a behavior does when it runs

## Core Terms

### BehaviorId

`BehaviorId` is the stable identifier for a behavior type.
It is derived from a canonical name and is intended to remain stable across save/load boundaries.

```rust
#[repr(transparent)]
pub struct BehaviorId(u64);
```

### Behavior

A `Behavior` is a normal ECS component that participates in staged execution.

It must be:

- `Component`
- `Clone`
- `Serialize`
- `DeserializeOwned`
- `Send + Sync + 'static`

```rust
pub trait Behavior:
    Component<Mutability = Mutable> + Clone + Serialize + DeserializeOwned + Send + Sync + 'static
{
    const KIND_NAME: &'static str;
    const KIND_ID: BehaviorId;
    const LANE_NAMES: &'static [&'static str];

    fn status(&self) -> BehaviorStatus;
    fn set_status(&mut self, status: BehaviorStatus);
}
```

The derive macro and helper attribute use the `behavior` namespace:

- `#[derive(Behavior)]`
- `#[behavior(kind = "...", lanes = ...)]` where `lanes` is a lane-name array or slice
- `#[behavior(status)]` for a non-default status field
- `#[behavior_component(...)]` as an attribute-style alternative

### BehaviorStatus

`BehaviorStatus` is the lifecycle state stored on each behavior component.

```rust
pub enum BehaviorStatus {
    Inactive,
    Running,
    Success,
    Cancelled,
    Error,
}
```

It answers a simple question: what is this behavior currently doing?

Behaviors transition to `Inactive` after they report a terminal result so the
component can stay resident without archetype churn.

`Inactive` is an inactive component state, not a plan outcome.

`BehaviorStatus` also supports string conversion for logs and tooling.

### BehaviorPlanState

`BehaviorPlanState` is the lifecycle state of the plan that owns the currently active phase.

```rust
pub enum BehaviorPlanState {
    Idle,
    Activating,
    Running,
    Success,
    Cancelled,
    Error,
}
```

It answers a different question: what is the plan as a whole doing?

### BehaviorMeta and BehaviorRegistry

`BehaviorMeta` stores static type metadata and the function pointers needed to move between runtime, serialized, and ECS forms.

`BehaviorRegistry` stores the registered metadata for all known behavior types.

`BehaviorRegistry` also owns the lane registry that maps lane names to bit positions and exposes helpers for:

- registering lane names
- registering typed lane labels
- building masks from strings or labels
- formatting masks back to strings

The registry is responsible for:

- mapping `BehaviorId` to metadata
- validating a phase against known types
- rejecting duplicate ids and conflicting metadata
- rejecting lane overlap within a phase

### Lanes

Lanes are conceptual concurrency tags.
They are not technical locks.

Lane names are registered through the `BehaviorRegistry` and resolved to bit positions for the compact runtime mask.

That means:

- lanes help the authoring and validation model
- lanes do not replace Bevy scheduling
- lanes do not imply shared memory synchronization
- lane names are the source of truth; the bitmask is a compact runtime form

### Plan and Phase

`Plan` is an ordered list of `Phase`s.

`Phase` is an ordered list of behavior snapshots that are intended to run concurrently.

Each phase must reject duplicate behavior types.
Each phase must also reject lane overlap when the lanes are meant to represent conflicting conceptual work.

Example:

```rust
let plan = plan![
    phase![Translate::new(...), Rotate::new(...)],
    phase![Translate::new(...), Scale::new(...)],
]?;
```

The important property is that each phase is a set of unique behavior types, not an unstructured bag of bytes.

## Runtime Forms

The crate distinguishes between authoring data, runtime data, and serialized snapshots.

### RuntimeBehavior

`RuntimeBehavior` is the hot-path erased representation of one behavior.

It stores:

- `BehaviorId`
- lane names
- lane mask
- static metadata
- an owned erased behavior value

This is the representation used when a phase is activated at runtime.

### SerializedBehavior

`SerializedBehavior` is the cold-path snapshot representation.

It stores:

- `BehaviorId`
- lane names
- lane mask
- lifecycle status
- serialized bytes

This form is used for:

- save/load
- export/import
- any cold-path transport that wants bytes instead of owned runtime values

### RuntimePhase and RuntimePlan

`RuntimePhase` stores ordered `RuntimeBehavior` values.

`RuntimePlan` stores ordered `RuntimePhase` values.

These are the forms used after compilation and validation.

### SerializedPhase and SerializedPlan

`SerializedPhase` stores ordered `SerializedBehavior` values.

`SerializedPlan` stores ordered `SerializedPhase` values.

### BehaviorPlan

`BehaviorPlan` is the runtime ECS component that owns the current plan state.

It stores:

- a `RuntimePlan`
- the current phase index
- the current `BehaviorPlanState`
- the active phase snapshot, if one exists

`BehaviorPlan` can be reset without cloning the whole plan.
That is important for looping or replaying scripted content.

### SerializedBehaviorPlan

`SerializedBehaviorPlan` is the save/load form of `BehaviorPlan`.

It stores:

- a `SerializedPlan`
- the current phase index
- the current `BehaviorPlanState`
- the active phase snapshot, if one exists

## Execution Flow

The runtime loop is intentionally simple:

1. A `BehaviorPlan` becomes dirty or is added to an entity.
2. `BehaviorsPlugin` queues the entity for activation or advancement.
3. The current phase is activated by inserting its behaviors onto the entity and marking them `Running`.
4. Behavior systems run and update their own component status.
5. Terminal behaviors transition to `Inactive` instead of being removed.
6. Those systems queue `BehaviorStatusBatch` commands.
7. `BehaviorStatusBatch` applies the changes directly to the owning plans.
8. Completed plans are queued for follow-up work instead of being rediscovered by a full change scan.
9. The plan consumes the status updates and decides whether the phase is complete.
10. When the phase completes, the plan advances to the next phase or terminates.

The crate uses a dirty-entity work queue so that plan processing stays dense and avoids unnecessary scanning.

## Validation Rules

### Per-phase uniqueness

A phase may not contain the same behavior type more than once.

This makes phase bookkeeping slot-based and keeps the runtime model compact.

### Lane compatibility

A phase may not include two behaviors whose lane names resolve to conflicting lane masks.

This is a conceptual rule, not a scheduler lock.

### Registry completeness

Any behavior that appears in a phase must be known to the registry before the phase is validated or compiled.

### Metadata consistency

When a runtime or serialized behavior is compiled, its static metadata must match the registry entry for its `BehaviorId`.

### Status field requirement

The derive macro expects a behavior to expose a status field of type `BehaviorStatus`.

The field may be named `status` or annotated with `#[behavior(status)]`.

## Public API Shape

The main public pieces are:

- `Behavior`
- `BehaviorDescribe`
- `BehaviorId`
- `BehaviorStatus`
- `BehaviorPlanState`
- `BehaviorMeta`
- `BehaviorRegistry`
- `LaneRegistry`
- `RuntimeBehavior`
- `SerializedBehavior`
- `BehaviorPlan`
- `SerializedBehaviorPlan`
- `BehaviorPlanWorkQueue`
- `BehaviorPlanCompletionQueue`
- `BehaviorsPlugin`
- `BehaviorsSet`
- `BehaviorStatusChanged`
- `BehaviorStatusBatch`
- `phase!`
- `plan!`

The generic authoring and runtime data structures are still available:

- `Plan`
- `Phase`
- `RuntimePlan`
- `RuntimePhase`
- `SerializedPlan`
- `SerializedPhase`

## Performance Model

The crate is designed around a few constraints:

- no runtime serde in the steady-state plan loop
- no global plan sharing requirement
- minimal per-phase bookkeeping
- batch command application instead of per-entry command spam
- phase activation uses owned runtime values instead of serialized bytes

The runtime model assumes that the hot path is:

- advance the plan
- apply the current phase
- update statuses
- move on

Anything that does not help that flow is cold-path work.

## Feature Flags

### derive

Enables the derive and helper attribute macros:

- `Behavior`
- `behavior_component`

### semantics

Enables optional interop with `bevy_semantics` for stable name-based identifiers.

### toggleables

Enables optional integration with `bevy_toggleables`.

## Example

```rust
use bevy::prelude::*;
use bevy_behaviors::prelude::*;
use serde::{Deserialize, Serialize};

const LANE_MOVE: [&str; 1] = ["demo.move"];

#[derive(Component, Clone, Debug, Serialize, Deserialize, Behavior)]
#[behavior(kind = "move_to", lanes = LANE_MOVE)]
pub struct MoveTo {
    start: Vec3,
    end: Vec3,
    speed: f32,
    status: BehaviorStatus,
}

impl MoveTo {
    pub fn new(start: Vec3, end: Vec3, speed: f32) -> Self {
        Self {
            start,
            end,
            speed,
            status: BehaviorStatus::Inactive,
        }
    }
}

let behavior_plan = plan![
    phase![MoveTo::new(Vec3::ZERO, Vec3::X, 1.0)],
    phase![MoveTo::new(Vec3::X, Vec3::new(2.0, 0.0, 0.0), 1.0)],
]?;
```

## Notes

- `Behavior` implementations can target the same entity, another entity, or any world data their systems choose to access.
- Lane names are intentionally conceptual. They are there to help authors and validation, not to serialize locking behavior into the runtime.
- The crate is intentionally friendly to scripted events and AI, not just short-lived one-shot component toggles.
