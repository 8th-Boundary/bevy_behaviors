# bevy_behaviors Developer Summary

## Mental Model

An entity may own one `Plan` component. A plan is an ordered list of phases,
and each phase activates a set of behavior components together.

The crate starts and stops components. Your systems implement what those
components actually do.

```text
Plan
  Phase 0: Translate + Rotate
  Phase 1: Scale
  Phase 2: Tint + Translate
```

Phase 1 does not start until every behavior in phase 0 reports a terminal
state.

"Concurrent" here means that every behavior in the phase is active during the
same part of the frame. Bevy's scheduler controls system concurrency. Optional
parallel transition producers and plan/lifecycle/reduction batches can also divide
large workloads across Bevy's compute pool.

## Important Files

- `src/behavior.rs`: `Behavior` trait and type-erased activation operations
- `src/codec.rs`: packed field codecs and alignment helpers
- `src/plan.rs`: plan storage, builder, queues, and phase progression
- `src/state.rs`: lifecycle enums and transition batching
- `src/plugin.rs`: Bevy schedule integration
- `src/semantics.rs`: compile-time behavior ontology and registration extensions
- `bevy_behaviors_derive/src/lib.rs`: `#[derive(Behavior)]`
- `tests/runtime.rs`: executable lifecycle examples and regression tests
- `examples/basic.rs`: visual walkthrough
- `examples/stress.rs`: large-scale runtime exercise
- `benches/stress.rs`: Criterion benchmarks

`spec.md` is the normative behavior contract. This file is the shorter
onboarding guide.

## Defining a Behavior

```rust
use bevy::prelude::*;
use bevy_behaviors::prelude::*;

#[derive(Component, Clone, Debug, Behavior)]
#[behavior_policy = "state_based"]
#[semantic(kind = "MoveTo")]
struct MoveTo {
    destination: Vec3,
    speed: f32,
    #[behavior_state]
    state: BehaviorState,
}
```

Every non-state field must implement `BehaviorFieldCodec`. The derive macro
encodes non-state fields into the plan's baked payload; the `#[behavior_state]`
field is initialized as `Inactive` on decode and set by the runtime on phase
entry.

Add `#[behavior_reuse]` to a `String` or vector of built-in primitives to
reuse resident capacity after transactional validation. Other fields retain the
normal codec path.

The derive macro is enabled by the default `derive` feature. A manual
`Behavior` implementation can provide a custom binary representation. The
default `semantics` feature requires every pushed behavior to implement
`SemanticComponent`; the derive generates both `SemanticType` and
`SemanticComponent` from the explicit semantic name.

Use `state_based` when the component should remain resident after a phase.
Use `composition_based` when it should be removed after the phase.

On phase entry, both policies decode the baked snapshot and insert or replace
the component. A state-based component is therefore refreshed from plan data
when its type appears again in a later phase.

Before decoding, phase entry registers the behavior's stable `Kind` and
`TypeId` with the semantic registry and binds the `Kind` to the current
world's `ComponentId`. Registration is idempotent and world-local. Plans retain
`Kind` and `TypeId`, but never retain `ComponentId`.

`BehaviorsPlugin` also installs `SemanticsPlugin` and bulk-registers the
compile-time `BEHAVIOR_SEMANTIC_KINDS` schema. The schema classifies both policy
kinds with a Cartesian edge addition. Each concrete behavior is then linked to
`BEHAVIOR` and to `policy_kind(T::POLICY)` through `USES_POLICY`.

Applications can prewarm that complete mapping with:

```rust
app.register_semantic_behavior::<MoveTo>();
```

## Building a Plan

```rust
fn build_plan() -> Result<Plan, BehaviorError> {
    let mut builder = PlanBuilder::new();

    builder.begin_phase()?;
    builder.push_behavior(&MoveTo {
        destination: Vec3::X,
        speed: 2.0,
        state: BehaviorState::Inactive,
    })?;
    builder.end_phase()?;

    builder.build()
}
```

Behaviors in one phase must have unique Rust types. Put repeated uses of the
same type in separate phases.

Cloning a plan is a supported way to reuse a baked definition across entities.
The clone shares immutable payload storage and starts from inactive runtime
state.

Insert the plan on an entity and install `BehaviorsPlugin`:

```rust
app.add_plugins(BehaviorsPlugin);

let plan = build_plan().expect("behavior plan must be valid");
commands.spawn((Transform::default(), plan));
```

Newly added `Plan` components are automatically queued in `PreUpdate`.
Mutating or replacing an existing `Plan` component does not automatically
enqueue it; call `PlanWorkQueue::enqueue(entity)` after replacement or reset.

## Writing the Behavior System

The live component state is authoritative for behavior logic. The plan tracks
matching terminal progress for orchestration, so terminal state changes must be
reported:

```rust
fn move_to_system(
    mut commands: Commands,
    mut changes: Local<BehaviorTransitionBatch>,
    mut query: Query<(Entity, &mut Transform, &mut MoveTo)>,
) {
    changes.clear();

    for (entity, mut transform, mut behavior) in &mut query {
        let from = behavior.state;

        if behavior.state == BehaviorState::Start {
            behavior.state = BehaviorState::Running;
        }

        // Perform movement here.
        if transform.translation == behavior.destination {
            behavior.state = BehaviorState::Success;
        }

        if behavior.state != from {
            changes.push(BehaviorTransition::new(
                entity,
                core::any::TypeId::of::<MoveTo>(),
                from,
                behavior.state,
            ));
        }
    }

    if !changes.is_empty() {
        commands.queue(std::mem::take(&mut *changes));
    }
}
```

`BehaviorTransitionBatch` uses inline storage and can be reused as a
`Local<BehaviorTransitionBatch>` to avoid allocating a new batch each frame.
The bundled examples show the equivalent lower-level `SmallVec` pattern.

Do not report a transition to `Inactive`. The runtime owns deactivation.

Active-to-active transitions are optional. For example, either report
`Start -> Success` directly, report only `Running -> Success` after local
startup, or report `Start -> Running` followed later by `Running -> Success`.

## Frame Flow

For a normal `Update` behavior system:

1. `PreUpdate`: the plugin activates a phase and inserts or refreshes behavior
   components with state `Start`.
2. `Update`: your systems perform work and queue transitions.
3. Deferred commands apply the transition batch.
4. `PostUpdate`: `BehaviorsSet::Control` applies external cancellation.
5. `PostUpdate`: the plugin exits a terminal phase and activates the next one.
6. A terminal execution publishes one `PlanOutcome`.

A newly activated next phase is visible to user behavior systems on the next
frame.

Use `BehaviorsSet::Advance` when ordering systems that consume completion
results or inspect components after phase exit.

## Completion, Failure, and Error

Prefer `PlanOutcome` when more than one system or plugin needs to observe
terminal executions:

```rust
fn observe_outcomes(mut outcomes: MessageReader<PlanOutcome>) {
    for outcome in outcomes.read() {
        match outcome.state {
            PlanState::Success => {}
            PlanState::Failure | PlanState::Cancelled | PlanState::Error => {}
            _ => unreachable!("PlanOutcome is always terminal"),
        }
    }
}
```

Each reader has its own cursor. The message includes the owning entity and its
runtime-local `PlanRunId`, so delayed consumers can distinguish a completed
execution from a replacement plan on the same entity.

`PlanCompletionQueue` remains available for a single-owner drain workflow:

```rust
fn handle_completed(
    mut completed: ResMut<PlanCompletionQueue>,
    plans: Query<&Plan>,
) {
    for entity in completed.drain() {
        if let Ok(plan) = plans.get(entity) {
            match plan.state() {
                PlanState::Success => {}
                PlanState::Failure | PlanState::Cancelled | PlanState::Error => {}
                _ => {}
            }
        }
    }
}
```

Register a same-frame completion handler in `PostUpdate` after the plugin:

```rust
app.add_systems(
    PostUpdate,
    handle_completed.after(BehaviorsSet::Advance),
);
```

Drain `PlanErrorQueue` for the concrete internal runtime error. Errors are
reported instead of panicking the app. Runtime error cleanup deactivates state-based
components and removes composition-based components from the current phase.

`PlanOutcome` broadcasts all terminal executions. `PlanCompletionQueue`
contains their deduplicated entity IDs for drain-based workflows.
`PlanErrorQueue` contains runtime validation, codec, activation, and reported
controller errors. An expected `BehaviorState::Failure` fails the phase,
cancels its still-active siblings, and publishes `PlanOutcome::Failure` without
creating a `PlanError`.

## Looping a Plan

Only inactive or terminal plans can be reset:

```rust
plan.reset_runtime()?;
work_queue.enqueue(entity);
```

Do not reset an active plan. Replace it with a newly built plan if gameplay
needs a different definition after the current plan has terminated.

To interrupt a plan externally, write `PlanCancellation::for_run(entity,
run_id)`. The targeted form cannot cancel a replacement run if the request is
delayed. `PlanCancellation::new(entity)` intentionally targets whichever run
is current when processed. Behaviors may still report their own `Cancelled` or
`Error` transitions. Never directly overwrite an active plan.

## Data and Persistence

The packed bytes are optimized initialization data, not a stable save format.
They may contain:

- Rust `TypeId` metadata outside the byte payload
- runtime-local Bevy `Entity` values
- architecture-sized `usize` or `isize`

`PlanRunId` is also runtime-local correlation state and is cleared by clone or
reset. It is not a save or network identifier.

Build a separate versioned DTO if plans need persistence or network transport.

## Verification

Run the crate checks from the workspace root:

```text
cargo fmt -p bevy_behaviors -- --check
cargo fmt --manifest-path bevy_behaviors/bevy_behaviors_derive/Cargo.toml -- --check
cargo test -p bevy_behaviors --all-features --lib --tests
cargo check -p bevy_behaviors --examples --all-features
cargo check -p bevy_behaviors --benches --all-features
cargo check -p bevy_behaviors --no-default-features --all-targets
cargo clippy -p bevy_behaviors --all-targets --all-features -- -D warnings
cargo clippy --manifest-path bevy_behaviors/bevy_behaviors_derive/Cargo.toml -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc -p bevy_behaviors --all-features --no-deps
```

When changing orchestration or allocation behavior, also run:

```text
cargo bench -p bevy_behaviors --bench stress
```
