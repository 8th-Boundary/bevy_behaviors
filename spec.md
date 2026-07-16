# bevy_behaviors Specification

## Purpose

`bevy_behaviors` orchestrates entity-owned plans made from ordered phases of
concurrent behavior components.

The crate owns orchestration:

- baking behavior snapshots into compact plan data
- activating and deactivating behavior components
- tracking terminal behavior transitions
- advancing phases and plans
- reporting completion and runtime failures

User code owns behavior logic. A behavior system reads and mutates its behavior
component, performs gameplay work, and reports lifecycle transitions.

## Non-Goals

The crate does not provide:

- AI policy or decision making
- a save-file format or schema migration
- persistence of packed behavior payloads
- reflection-driven execution
- automatic behavior ticking
- synchronization or locking between behaviors

`TypeId` and encoded `Entity` values are runtime-local. Packed plan data is not
a persistence format. With semantic integration, `Kind` is stable across
builds, but that does not make the surrounding plan representation persistent.

## Behavior Contract

A behavior is a mutable Bevy component implementing:

```rust
pub trait Behavior:
    Component<Mutability = Mutable> + Send + Sync + 'static
{
    const POLICY: BehaviorPolicy;
    const ALIGN: usize;

    fn encode_len(&self) -> usize;
    fn encode(&self, out: &mut [u8]) -> Result<(), BehaviorError>;
    fn decode(bytes: &[u8]) -> Result<Self, BehaviorError>;

    fn state(&self) -> BehaviorState;
    fn set_state(&mut self, state: BehaviorState);
}
```

`#[derive(Behavior)]` generates this implementation for named-field structs.
Exactly one field must use `#[behavior_state]` and have type `BehaviorState`.

The optional type attribute is:

```rust
#[behavior_policy = "state_based"]
#[behavior_policy = "composition_based"]
```

The default policy is `state_based`.

With the default `semantics` feature, a derived behavior must also declare:

```rust
#[semantic(kind = "MoveTo")]
```

The derive generates `SemanticComponent` automatically. Manual behavior
implementations must implement that trait themselves. `PlanBuilder` accepts
only `Behavior + SemanticComponent` while the feature is enabled.

## Lifecycle States

### BehaviorState

- `Inactive`: resident but not executing
- `Start`: activated this phase and awaiting user-system startup work
- `Running`: active
- `Success`: completed successfully
- `Cancelled`: terminated without success
- `Error`: failed

Behavior systems must report terminal state changes through
`BehaviorTransitionBatch`. Active-to-active transitions such as
`Start -> Running` may be reported, but can be skipped; terminal transitions
from any active state are accepted.

Transitions to `Inactive` are owned by the orchestration runtime and are
rejected when reported by behavior systems.

### PhaseStatus and PlanState

Phases and plans use the same broad lifecycle:

- inactive
- running
- success
- cancelled
- error

A phase completes when all of its behaviors are terminal.

- any behavior error makes the phase and plan error
- otherwise, any cancellation makes the phase and plan cancelled
- otherwise, the phase succeeds

The plan succeeds after its final phase succeeds.

## Activation Policies

### StateBased

The component remains on the entity after phase exit. Exit sets its state to
`Inactive`.

Use this when avoiding archetype churn matters more than filtering inactive
components from user behavior queries.

### CompositionBased

The component is inserted on phase enter and removed on phase exit.

Use this when behavior systems should only query active components and phase
transition churn is acceptable.

## Plan Representation

A baked plan contains immutable, reference-counted definition data:

- phase ranges
- behavior metadata
- runtime type operations
- aligned packed behavior bytes

Mutable runtime state is stored separately:

- `PlanState`
- `PhaseState`
- `PhaseProgress`
- current per-behavior states

Cloning a `Plan` shares the immutable definition instead of copying all encoded
payloads. The cloned plan starts with fresh inactive runtime state, even when
the source plan is running or terminal.

Plan definition fields are private. Callers inspect them through:

- `phases`
- `behaviors`
- `data`
- `phase`
- `behavior`
- `behavior_bytes`

`behavior_bytes_mut` uses copy-on-write and is intended for controlled runtime
patching. The caller must preserve the codec format.

Behavior metadata retains both runtime-local `TypeId` and stable `Kind` when
semantic integration is enabled. It never contains Bevy `ComponentId`, which
is world-local.

With semantic integration enabled, the runtime ontology contains:

- the compile-time `BEHAVIOR_SEMANTIC_KINDS` declaration group
- `STATE_BASED_POLICY is_a BEHAVIOR_POLICY`
- `COMPOSITION_BASED_POLICY is_a BEHAVIOR_POLICY`
- `USES_POLICY is_a Relation`
- each concrete behavior kind `is_a BEHAVIOR`
- each concrete behavior kind `USES_POLICY` its declared policy kind

Schema declarations are registered in bulk. The two policy taxonomy edges are
the Cartesian product of the policy lane, `is_a`, and `BEHAVIOR_POLICY`.

## Building Plans

`PlanBuilder` is the only supported plan-construction path.

```rust
let mut builder = PlanBuilder::new();
builder.begin_phase()?;
builder.push_behavior(&move_to)?;
builder.push_behavior(&rotate_to)?;
builder.end_phase()?;
let plan = builder.build()?;
```

Builder invariants:

- a behavior can only be pushed while a phase is open
- a phase cannot contain the same behavior type twice
- phase ranges are contiguous
- payload offsets honor `Behavior::ALIGN`
- offsets and lengths fit the plan's 32-bit representation
- phase behavior counts fit `u16` progress counters
- failed pushes do not leave partially encoded payloads

`build` automatically closes an open phase.

## Runtime Scheduling

`BehaviorsPlugin` installs:

- `PlanWorkQueue`
- `PlanCompletionQueue`
- `PlanFailureQueue`
- a wrapping internal plan clock
- `SemanticsPlugin` and the behavior ontology when the `semantics` feature is enabled

Schedule flow:

1. `PreUpdate` enqueues newly added plans.
2. `PreUpdate` drives queued plans and activates the current phase.
3. User behavior systems run, normally in `Update`.
4. User systems mutate components and queue `BehaviorTransitionBatch`.
5. The batch updates plan progress and enqueues affected plans.
6. `PostUpdate` exits terminal phases and advances or completes plans.

The work and completion queues deduplicate entities.

## Failure Model

Recoverable runtime errors do not panic the Bevy app.

When activation, decoding, or transition validation fails:

- the plan becomes `PlanState::Error`
- the current phase becomes `PhaseStatus::Error`
- a `PlanFailure` is appended to `PlanFailureQueue`
- the entity is appended to `PlanCompletionQueue`

Applications should drain `PlanFailureQueue` for logging, telemetry, or
despawning failed entities.

## Codec Contract

`BehaviorFieldCodec` is fallible and bounds-checks reads and writes.

Built-in codecs cover:

- booleans
- integer and floating-point primitives
- `usize` and `isize`
- `Entity`
- `Vec2`, `Vec3`, `Vec4`, and `Quat`
- `Color`
- behavior lifecycle enums
- `Option<T>`
- arrays
- `Vec<T>`
- `String`

All integer and floating-point values use little-endian encoding.

Users may implement `BehaviorFieldCodec` for additional field types. A custom
codec must make `encode_len`, `encode`, `decode`, and `ALIGN` agree.

## Reset Rules

`Plan::reset_runtime` only accepts inactive or terminal plans. Resetting an
active plan returns `BehaviorError::CannotResetActivePlan`.

This guard prevents active composition-based components from being orphaned.
After a successful reset, enqueue the owning entity in `PlanWorkQueue`.

## Performance Rules

- no reflection in the runtime path
- no serialization work during steady-state behavior ticks
- one packed allocation for baked payloads
- immutable plan definitions are shared across clones
- transitions are batched
- queued work is entity-deduplicated
- inactive state-based components avoid archetype churn

Performance-sensitive changes should be checked against `benches/stress.rs`.
