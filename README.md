# bevy_behaviors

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
is usable, but `0.1.x` releases may make breaking API changes.

The repository currently supports Git dependencies and is intentionally marked
`publish = false`. The packed plan representation is runtime initialization
data, not a stable save or network format.

## Bevy Compatibility

| bevy_behaviors | Bevy |
| --- | --- |
| `0.1.x` | `0.19.x` |

The minimum supported Rust version is `1.95.0`.

## Features

- Ordered phases with concurrent behavior activation
- State-based and composition-based component lifecycles
- Packed, aligned behavior snapshots
- Batched behavior transitions
- Deduplicated plan work and completion queues
- Recoverable runtime failure reporting
- Compile-time semantic `Kind` identity, behavior ontology, and world-local component registration
- Optional `#[derive(Behavior)]` support; derive and semantics are enabled by default
- Basic, stress, and Criterion benchmark targets

## Installation

Until a crates.io release is enabled:

```toml
[dependencies]
bevy_behaviors = { git = "https://github.com/8th-Boundary/bevy_behaviors" }
```

To implement `Behavior` manually without the derive macro:

```toml
[dependencies]
bevy_behaviors = {
    git = "https://github.com/8th-Boundary/bevy_behaviors",
    default-features = false,
}
```

## Quick Start

```rust
use bevy::prelude::*;
use bevy_behaviors::prelude::*;
use std::any::TypeId;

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
    mut commands: Commands,
    mut transitions: Local<BehaviorTransitionBatch>,
    mut behaviors: Query<(Entity, &mut Transform, &mut MoveTo)>,
) {
    transitions.clear();

    for (entity, mut transform, mut behavior) in &mut behaviors {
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

        if behavior.state != from {
            transitions.push(BehaviorTransition::new(
                entity,
                TypeId::of::<MoveTo>(),
                from,
                behavior.state,
            ));
        }
    }

    if !transitions.is_empty() {
        commands.queue(std::mem::take(&mut *transitions));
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
        .add_systems(Startup, setup)
        .add_systems(Update, move_to_system)
        .run();
}
```

Behavior systems must report terminal state changes. Active-to-active changes
such as `Start -> Running` may be reported, but can be skipped; terminal
transitions from any active state are accepted.

With the default `semantics` feature, the `Behavior` derive also implements
`SemanticComponent`. `MoveTo::KIND` is a stable compile-time identity, while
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

Manual `Behavior` implementations must also implement `SemanticComponent`
when semantics are enabled.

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
5. `PostUpdate` exits the completed phase and advances the plan.

Use `BehaviorsSet::Advance` to order systems that consume same-frame
completion results.

See [summary.md](summary.md) for the developer onboarding guide and
[spec.md](spec.md) for the normative runtime contract.

## Activation Policies

- `state_based`: the component remains resident and becomes `Inactive` on
  phase exit.
- `composition_based`: the component is removed on phase exit.

Both policies decode the baked snapshot on phase entry and insert or replace
the component. Semantic component and ontology registration happens first; a
registration conflict uses the ordinary recoverable plan-failure path and does
not insert the conflicting behavior.

## Examples

```text
cargo run -p bevy_behaviors --example minimal
cargo run -p bevy_behaviors --example basic
cargo run -p bevy_behaviors --example stress --release
cargo bench -p bevy_behaviors --bench stress
```

`minimal` is headless. The `basic` and `stress` examples require a
graphics-capable environment. `minimal` verifies that the kind stored in each
plan entry matches the compile-time behavior identity and that first entry
registers the component automatically. The visual examples show the number of
world-local semantic behavior mappings populated by the running plans. The
visual examples declare their kinds with `semantic_kinds!`, bulk-register the
generated descriptor slice, and prewarm their behavior ontology.

The stress visualization gives every phase a visible translation and targets
all selected behaviors to the same randomized 1.5–3.0 second duration. Its HUD
reports total cubes, active plans, animating cubes, and active behavior entries
separately; “cubes” is population, not an activity count.

### Latest Criterion Results

Default configuration: 1,024 entities, eight phases, one to four behaviors per
phase, and 32 updates per steady-state sample.

| Benchmark | Time |
| --- | --- |
| App construction | `682.80 us - 694.02 us` |
| Scene preparation | `1.8888 ms - 1.9047 ms` |
| Batch spawn | `146.84 us - 150.03 us` |
| 32 steady-state updates | `2.6159 ms - 2.8687 ms` |
| First activation, automatic semantics | `1.2374 ms - 1.2499 ms` |
| First activation, semantics prewarmed | `1.2209 ms - 1.2363 ms` |
| First activation, components preloaded | `807.60 us - 822.06 us` |

Schema installation adds roughly 40 microseconds to app construction in this
fixture. Automatic kind, component, and ontology validation adds roughly 0.07
milliseconds across the first activation of 1,024 entities; steady-state
updates remain within the previous measurement range.

## Development

From the workspace root:

```text
cargo fmt -p bevy_behaviors -- --check
cargo fmt --manifest-path bevy_behaviors/bevy_behaviors_derive/Cargo.toml -- --check
cargo test -p bevy_behaviors --all-features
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
