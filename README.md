# bevy_behaviors

[![Release](https://img.shields.io/github/v/release/8th-Boundary/bevy_behaviors)](https://github.com/8th-Boundary/bevy_behaviors/releases)
[![License](https://img.shields.io/badge/license-MIT-blue.svg)](#license)

`bevy_behaviors` provides packed, entity-owned behavior plans for Bevy ECS.
Plans contain ordered phases, each phase activates one or more behavior
components, and user systems report lifecycle transitions that advance the
plan.

The crate is aimed at scripted sequences, gameplay state orchestration, NPC
routines, staged effects, and similar workflows where behavior logic should
remain in ordinary Bevy systems.

## Status

This project is pre-release software. The runtime is tested and the public API
is usable, but pre-`1.0` releases may make breaking API changes.

Released tags support Git dependencies. The development version uses a sibling
semantics checkout and is marked `publish = false`. Packed plan data is runtime
initialization data, not a stable save or network format.

## Bevy Compatibility

| bevy_behaviors | Bevy |
| --- | --- |
| `0.3.x` development | `0.20.x` |
| `0.2.x` | `0.19.x` |
| `0.1.x` | `0.19.x` |

The minimum supported Rust version is `1.95.0`.

## Features

- Ordered phases with concurrent behavior activation
- Composable packed plan fragments for planner-produced behavior segments
- State-based and composition-based component lifecycles
- Packed, aligned behavior snapshots
- Batched behavior transitions
- Deduplicated plan work and completion queues
- First-class external plan cancellation with stale-run targeting
- Multi-reader terminal `PlanOutcome` broadcasts
- Runtime-local `PlanRunId` correlation across replacement and reset
- Distinct expected gameplay failure and diagnosable internal errors
- Recoverable runtime error reporting through `PlanErrorQueue`
- Compile-time semantic `Kind` identity, behavior ontology, and world-local component registration
- Packed `StableId` behavior fields through the default `stable_id` feature
- Optional `#[derive(Behavior)]` support; derive and semantics are enabled by default
- Minimal, cancellation, basic, stress, and Criterion benchmark targets

## Installation

Until a crates.io release is enabled, pin a release tag for reproducible builds:

```toml
[dependencies]
bevy_behaviors = { git = "https://github.com/8th-Boundary/bevy_behaviors", tag = "v0.2.0" }
```

The default feature set includes semantic integration. Release `v0.2.0` pins
its `bevy_semantics 0.3.0` source revision, so consumers do not need the sibling
workspace layout used by this repository's maintainers.

The current development version depends on the sibling `bevy_semantics` 0.4
checkout. Use it from this workspace until a compatible semantics release is
available:

```toml
[dependencies]
bevy_behaviors = { path = "../bevy_behaviors" }
```

The unreleased `0.3.0` line adds expected gameplay failure, composable plan
fragments, general `SemanticType` integration, and shared stable-ID fields.

To implement `Behavior` manually without the derive macro:

```toml
[dependencies]
bevy_behaviors = {
    git = "https://github.com/8th-Boundary/bevy_behaviors",
    tag = "v0.2.0",
    default-features = false,
}
```

## Quick Start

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

fn move_to_system(
    time: Res<Time>,
    mut transitions: BehaviorTransitionWriter<MoveTo>,
    mut behaviors: Query<(Entity, &mut Transform, &mut MoveTo)>,
) {
    for (entity, mut transform, mut behavior) in &mut behaviors {
        if !behavior.state.is_active() {
            continue;
        }
        let from = behavior.state;

        if behavior.state == BehaviorState::Start {
            behavior.state = BehaviorState::Running;
        }

        let offset = behavior.destination - transform.translation;
        let distance = offset.length();
        let step = behavior.speed * time.delta_secs();
        if distance <= step || distance < 0.0001 {
            transform.translation = behavior.destination;
            behavior.state = BehaviorState::Success;
        } else {
            transform.translation += offset / distance * step;
        }

        if behavior.state != from && behavior.state.is_terminal() {
            transitions.push(entity, from, behavior.state);
        }
    }
}

fn setup(mut commands: Commands) {
    commands.spawn((
        Transform::default(),
        build_plan().expect("behavior plan must be valid"),
    ));
}

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins(BehaviorsPlugin)
        .register_behavior_transitions::<MoveTo>()
        .add_systems(Startup, setup)
        .add_systems(Update, move_to_system)
        .run();
}
```

Behavior systems must report terminal state changes. Active-to-active changes
such as `Start -> Running` may be reported, but can be skipped; terminal
transitions from any active state are accepted.

The typed writer keeps its queue allocation and lets systems for different
behavior types run concurrently when their other accesses allow it. For delayed
work, capture `plan.transition_token::<MoveTo>()` and report the result with
`writer.push_token(entity, token, from, to)`; old run or phase results are ignored.
The original `BehaviorTransitionBatch` command remains available.

For frequently activated state-based behaviors, also call
`register_behavior_lifecycle::<MoveTo>()`. Single-behavior phases are then
batched by type and reset resident components in ordinary systems. For common
two-behavior phases, `register_behavior_pair::<MoveTo, TurnTo>()` also batches
ordered entry and exit when both components are resident and semantics are
registered. Register a three-behavior combination with
`register_behavior_triple::<MoveTo, TurnTo, Watch>()`. Wider phases and
structural changes use the ordered fallback.

For a large query of one behavior type, use `ParallelBehaviorTransitionWriter<T>`
with `query.par_iter_mut().for_each_init(|| writer.local(), |writer, item| { ... })`.
Each entity's transitions must be submitted in order by one worker. Multiple
systems using this writer can run concurrently when their other accesses allow it.
Parallel plan driving, lifecycle, and reduction batches are separately opt-in through
`BehaviorParallelism`: benchmark them first, as grouping can cost more than it saves.
Parallel driving may reorder deferred commands between different entities.
`UnifiedBehaviorTransitions(true)` optionally collects transitions across types
and groups reduction by entity. It can cost more than the default reducers;
benchmark with your workload before enabling it.

For expensive decisions, add `DecisionSchedulingPlugin` and use
`DecisionQueue::schedule_staggered` to spread initial wakeups over multiple
updates. Reschedule after a decision with `schedule_after`, and call `wake` or
`wake_urgent` when a relevant event occurs. Consume urgent wakeups first and
limit normal work to a per-update budget. The queue does not pause running
actions or detect game-specific changes automatically. See
[`examples/staggered.rs`](examples/staggered.rs).

For a 500,000-agent visual and headless comparison, see
[`examples/agent_view.rs`](examples/agent_view.rs) and its
[measurement guide](docs/agent-view.md).

For mostly inactive resident components, call `track_active_behaviors::<MoveTo>()`
and iterate `Res<ActiveBehaviors<MoveTo>>` entity IDs with `Query::get_mut`.
Tracking is opt-in and covers activations after registration; handle missing
entities because despawns and external removals are cleaned up in PostUpdate.
Report terminal transitions to maintain the set. If external code changes a
state without reporting it, call `ActiveBehaviors::reconcile` explicitly.
Dense queries are usually preferable when most instances are active.

Clone a plan and call `plan.bind_behavior(index, &value)` to customize a slot
without copying its shared phase metadata. The encoded value must have the same
size as the template slot. On derived behaviors, `#[behavior_reuse]` on a
`String` or a vector of primitive values reuses its allocation on activation;
all fields are validated before the resident component changes.
For many unique plans with repeated behavior types,
`PlanBuilder::new().with_compact_runtime()` deduplicates type operations at the
cost of an extra lookup during phase changes.

With the default `semantics` feature, the `Behavior` derive implements both
`SemanticType` and `SemanticComponent`. `MoveTo::KIND` is a stable compile-time identity, while
the existing `TypeId` remains the Rust runtime identity stored in the plan.
The first time `MoveTo` enters a particular world, the runtime establishes:

```text
MoveTo::KIND ↔ TypeId::of::<MoveTo>() ↔ that world's ComponentId
MoveTo::KIND --is_a--> BEHAVIOR
MoveTo::KIND --USES_POLICY--> STATE_BASED_POLICY
```

On registration, the kind is also classified as `BEHAVIOR` and linked through
`USES_POLICY` to either `STATE_BASED_POLICY` or `COMPOSITION_BASED_POLICY`.
`BehaviorsPlugin` installs `SemanticsPlugin` and seeds the namespaced
`BEHAVIOR_SEMANTIC_KINDS` group. Those declarations come from
`semantic_kinds!`; the two built-in policy kinds are classified under
`BEHAVIOR_POLICY` with a Cartesian edge addition.

No `ComponentId` is stored in a plan. `BehaviorSemanticAppExt` can prewarm the
complete component mapping and ontology classification before first execution:

```rust
app.register_semantic_behavior::<MoveTo>();
```

Manual `Behavior` implementations put `KIND` and `KIND_NAME` on
`SemanticType`, then add an empty `SemanticComponent` implementation when
semantics are enabled.

The redundant double-derive form is supported with an explicit marker:

```rust
#[derive(Component, Behavior, SemanticComponent)]
#[semantic(kind = "MoveTo", standalone)]
struct MoveTo {
    #[behavior_state]
    state: BehaviorState,
}
```

## Runtime Model

1. Newly added plans are queued in `PreUpdate`.
2. The plugin activates the current phase with component state `Start`.
3. User systems run and queue `BehaviorTransitionBatch` commands.
4. Terminal transitions enqueue the owning plan.
5. `PostUpdate` applies external cancellation after user finalization.
6. `PostUpdate` exits the completed phase and advances the plan.
7. Terminal plans publish `PlanOutcome` for independent readers.

Use `BehaviorsSet::Advance` to order systems that consume same-frame
completion results.

## Cancellation and Terminal Outcomes

Request orchestration-level cancellation through the registered message:

```rust,ignore
fn cancel_plan(
    entity: Entity,
    run_id: PlanRunId,
    mut cancellations: MessageWriter<PlanCancellation>,
) {
    cancellations.write(PlanCancellation::for_run(entity, run_id));
}
```

`PlanCancellation::new(entity)` cancels whichever nonterminal run is current
when the request is processed. `PlanCancellation::for_run(entity, run_id)` is
the stale-safe form: it does nothing if the entity has already started a
replacement run.

Cancellation is applied in `BehaviorsSet::Control`, after
`BehaviorsSet::Finalize` and before `BehaviorsSet::Advance`. It exits active
components through their normal activation policy, makes the plan terminal
with `PlanState::Cancelled`, and publishes an ordinary terminal outcome. A
phase that was already terminal keeps its existing outcome; an error already
recorded in a partially terminal phase retains the normal error-first outcome
precedence.

Expected world-level failure is distinct from an internal execution error:

- `BehaviorState::Failure` means the behavior was valid but the world prevented
  completion, such as a vanished target or blocked route.
- `BehaviorState::Error` means the behavior controller detected an unexpected
  contract or implementation error.

Both states terminate the phase and appear in `PlanOutcome`. Expected failure
fails the phase immediately, cancels its still-active sibling slots, and does
not enter the diagnostic queue. Reported controller errors and runtime codec,
registration, or validation errors are appended to `PlanErrorQueue`.

Read terminal outcomes without taking them away from other consumers:

```rust,ignore
fn observe_outcomes(mut outcomes: MessageReader<PlanOutcome>) {
    for outcome in outcomes.read() {
        println!(
            "entity {:?}, run {}, state {}",
            outcome.entity, outcome.run_id, outcome.state
        );
    }
}
```

`PlanCompletionQueue` remains available for single-owner drain workflows.
Use `PlanOutcome` when multiple plugins, telemetry, or planning systems need to
observe the same terminal execution.

See [summary.md](summary.md) for the developer onboarding guide and
[spec.md](spec.md) for the normative runtime contract.

## Activation Policies

- `state_based`: the component remains resident and becomes `Inactive` on
  phase exit.
- `composition_based`: the component is removed on phase exit.

Both policies decode the baked snapshot on phase entry and insert or replace
the component. Semantic component and ontology registration happens first; a
registration conflict uses the ordinary recoverable plan-error path and does
not insert the conflicting behavior.

## Examples

```text
cargo run -p bevy_behaviors --example minimal
cargo run -p bevy_behaviors --example cancellation
cargo run -p bevy_behaviors --example basic
cargo run -p bevy_behaviors --example stress --release
cargo bench -p bevy_behaviors --bench stress
```

`minimal` and `cancellation` are headless. The `basic` and `stress` examples require a
graphics-capable environment. `minimal` verifies that the kind stored in each
plan entry matches the compile-time behavior identity and that first entry
registers the component automatically. The visual examples show the number of
world-local semantic behavior mappings populated by the running plans. The
visual examples declare their kinds with `semantic_kinds!`, bulk-register the
generated descriptor slice, and prewarm their behavior ontology.

`cancellation` targets one active `PlanRunId` and demonstrates that two
independent message readers both receive the same terminal `PlanOutcome`.

The stress visualization gives every phase a visible translation and targets
all selected behaviors to the same randomized 1.5–3.0 second duration. Its HUD
reports total cubes, active plans, animating cubes, and active behavior entries
separately; “cubes” is population, not an activity count.

The [performance report](docs/performance-results.md) includes workloads,
results, and commands for the Bevy 0.20 optimization comparison. The stress
benchmark reports 32 updates per steady-state sample; its first-update timing
includes gameplay systems. Setup, validation, and world teardown are outside
those timed sections.

## Development

From the workspace root:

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

Contribution guidance is in [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Licensed under the [MIT License](LICENSE).
