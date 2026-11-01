# bevy_behaviors Specification

## Purpose

`bevy_behaviors` orchestrates entity-owned plans made from ordered phases of
concurrent behavior components.

The crate owns orchestration:

- baking behavior snapshots into compact plan data
- activating and deactivating behavior components
- tracking terminal behavior transitions
- advancing phases and plans
- reporting completion, expected failure, and internal runtime errors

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

The derive generates `SemanticType` and `SemanticComponent` automatically.
Manual behavior implementations must implement both contracts themselves.
`PlanBuilder` accepts
only `Behavior + SemanticComponent` while the feature is enabled.

## Lifecycle States

### BehaviorState

- `Inactive`: resident but not executing
- `Start`: activated this phase and awaiting user-system startup work
- `Running`: active
- `Success`: completed successfully
- `Failure`: expected world conditions prevented completion
- `Cancelled`: terminated without success
- `Error`: unexpected controller or runtime error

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

- runtime-local `PlanRunId`
- `PlanState`
- `PhaseState`
- `PhaseProgress`
- current per-behavior states

Cloning a `Plan` shares the immutable definition instead of copying all encoded
payloads. The cloned plan starts with fresh inactive runtime state, even when
the source plan is running or terminal. A clone has no `PlanRunId` until it is
admitted for execution.

Plan definition fields are private. Callers inspect them through:

- `phases`
- `behaviors`
- `data`
- `phase`
- `behavior`
- `behavior_bytes`

`behavior_bytes_mut` uses copy-on-write and is intended for controlled runtime
patching. The caller must preserve the codec format.

`bind_behavior` encodes a value into an existing same-type, same-size slot.
It leaves the plan unchanged on failure and shares the template's immutable
phase and behavior metadata.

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
- `PlanErrorQueue`
- `PlanCancellation` messages
- `PlanOutcome` messages
- a wrapping internal plan clock
- a runtime-local plan-run counter
- `SemanticsPlugin` and the behavior ontology when the `semantics` feature is enabled

Schedule flow:

1. `PreUpdate` enqueues newly added plans.
2. `PreUpdate` drives queued plans and activates the current phase.
3. User behavior systems run, normally in `Update`.
4. User systems mutate components and queue `BehaviorTransitionBatch`.
5. The batch updates plan progress and enqueues affected plans.
6. `PostUpdate` `BehaviorsSet::Control` applies external cancellation after user finalization.
7. `PostUpdate` exits terminal phases and advances or completes plans.
8. Each newly terminal execution publishes exactly one `PlanOutcome`.

The work and completion queues deduplicate entities.

Typed transition writers reduce before plan control. Parallel producers retain
worker-local buffers; submissions for an individual entity must be ordered on
one worker. Parallel reduction preserves that per-entity order. Parallel
orchestration is opt-in through `BehaviorParallelism`.

Typed lifecycle registration may batch resident single-behavior phases and
registered pairs of state-based behaviors. Ordered fallback remains available
for other phases, missing components, and semantic registration. Entry failure
rolls back already-entered siblings in reverse order.

Sparse active tracking is maintained by lifecycle operations, reported terminal
transitions, and component-removal events. Applications that mutate behavior
state without reporting the transition must explicitly reconcile the set.

## External Cancellation and Outcomes

`PlanCancellation::new(entity)` targets the current nonterminal execution.
`PlanCancellation::for_run(entity, run_id)` applies only when that exact
runtime execution remains current. A stale targeted request is ignored.

Cancellation rules:

- cancellation is orchestration-level and does not require behavior-system acknowledgement
- cancellation is processed after `BehaviorsSet::Finalize` and before `BehaviorsSet::Advance`
- active state-based components become `Inactive` on phase exit
- active composition-based components are removed on phase exit
- remaining active slots are recorded as cancelled
- an already terminal phase preserves its existing outcome
- an error recorded before cancellation retains normal error-first phase precedence
- repeated cancellation is idempotent
- missing entities and missing plans are ignored
- cancellation does not produce `PlanError`

Every admitted plan execution receives a runtime-local `PlanRunId`. Cloning or
resetting a plan clears the ID; the next admitted execution receives a new one.
The ID is correlation data, not a stable save or network identifier.

Every execution publishes at most one `PlanOutcome { entity, run_id, state }`
when it reaches `Success`, `Failure`, `Cancelled`, or `Error`. `PlanOutcome` is a Bevy
message so independent readers do not consume outcomes from each other.
`PlanCompletionQueue` remains the entity-deduplicated single-owner drain API.

## Failure and Error Model

Expected gameplay failure uses `BehaviorState::Failure`, propagates through
`PhaseStatus::Failure` and `PlanState::Failure`, and publishes an ordinary
terminal outcome. The phase fails immediately and records its still-active
sibling slots as cancelled. Expected failure does not enter the diagnostic
error queue.

Recoverable internal runtime errors do not panic the Bevy app.

When activation, decoding, or transition validation fails:

- the plan becomes `PlanState::Error`
- the current phase becomes `PhaseStatus::Error`
- a `PlanError` is appended to `PlanErrorQueue`
- the entity is appended to `PlanCompletionQueue`

Applications should drain `PlanErrorQueue` for logging, telemetry, or recovery
from malformed plans and violated runtime contracts.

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
