Performance and architecture audit — 2026-10-31

Historical audit: this describes the implementation before the Bevy 0.20
migration and optimization work. See [performance results](performance-results.md)
for the implemented paths, measured changes, and remaining limitations.

The [second audit](performance-audit-round-2.md) reviews the remaining costs in
the updated Bevy 0.20 implementation.

Keep the component-and-phase API. The best candidate architecture is a shared immutable plan definition, a compact per-entity execution cursor, and typed lifecycle queues processed by ordinary Bevy systems. Reserve deferred world mutation for structural changes. A wholesale replacement with a behavior-tree interpreter would give up useful ECS scheduling without addressing the main costs found here.

This is a source audit, not a benchmark result. No runtime changes or benchmarks were performed. Findings below identify concrete work in the implementation; their frame-time impact remains to be measured.

The crate executes ordered phases containing concurrent behavior components. User systems implement the behavior logic; the crate handles activation, completion, cancellation, and failure. It does not choose actions or perform AI planning. Payload decoding happens on activation, not on every behavior tick.

Several foundations are already good: gameplay uses typed queries; orchestration uses a cached `SystemParam`; plan clones share immutable payloads; orchestration has a deduplicated work queue; and state-based components are overwritten in place when already present. These should be retained.

**Highest-value opportunities**

| Priority | Finding | Proposed change | Where it matters |
|---|---|---|---|
| 1 | Transition reduction and all phase entry/exit run through commands with exclusive `World` access. | Retained transition queues, a normal query-based reducer, then typed lifecycle systems. | Large completion bursts; multicore scaling. |
| 2 | Admission scans every `Plan` each update; example systems also scan inactive resident behaviors. | Event-driven plan admission; optional sparse active sets for behavior execution. | Hundreds of thousands of mostly idle entities. |
| 3 | Fixed-array decoding and transition batch ownership cause avoidable heap work. | Safe stack array decoding and buffers that survive consumption. | Frequent activation and large transition batches. |
| 4 | Every activation repeats semantic registration/classification checks. | Validate once per type and registry revision at a lifecycle boundary. | Many entities activating the same types. |
| 5 | Every terminal slot queues its plan, and every transition linearly searches the phase by type. | Queue only when the phase needs advancing; add validated slot tokens for wide phases. | Staggered sibling completion; wide phases. |
| 6 | A plan and every lifecycle command carry four separate reference-counted slices. | One shared definition handle; optionally shared templates with per-agent parameters. | Large populations and repeated routines. |

Fix the benchmark methodology before assigning speedup targets to these changes.

**1. Move lifecycle work out of exclusive world access**

[`BehaviorTransitionBatch::apply`](../src/state.rs#L377) performs entity lookups, mutates plans, collects errors, and fills the work queue while holding `&mut World`. [`ApplyPhaseEnter` and `ApplyPhaseExit`](../src/plan/commands.rs#L51) then invoke world-based function pointers for every behavior. The normal [`process_plan_queue`](../src/plugin.rs#L134) is also serial, although it is already a regular system rather than an exclusive system.

Independent gameplay systems can run concurrently when their component/resource accesses permit it. Their completion processing still converges on these serial paths. Adding more worker threads cannot parallelize that portion automatically.

Start with retained producer queues and a reducer using `Query<&mut Plan>`. That removes unnecessary exclusive access without requiring parallel reduction immediately. If profiling justifies it, group transitions by entity, process distinct plans in parallel, and merge work/errors/outcomes once. Allocate run IDs and publish messages at a controlled boundary.

For phase lifecycle work, register a generic system per behavior type. Existing state-based components can be reset/deactivated through `Query<&mut T>`; missing components and composition-based removal still require a structural commit. Grouping requests by type also improves locality. Keep small batches serial to avoid task overhead.

Do not have every gameplay system write a single shared `ResMut<TransitionQueue>` or query `&mut Plan`: that would introduce scheduler conflicts between otherwise independent behavior types. Use queues per type or producer, with cached `SystemParam` state and reusable storage. Within one behavior type, large entity sets can use parallel query iteration where the gameplay logic permits it.

**2. Remove work proportional to idle population**

[`enqueue_added_plans`](../src/plugin.rs#L105) uses `Added<Plan>`. In the resolved Bevy 0.19 implementation, this checks change ticks for every matching entity, even when nothing was added. Thus the work queue does not make the complete runtime idle cost proportional only to changed plans. A component-add hook/observer can enqueue plans at insertion, while preserving automatic admission and its activation timing. Existing explicit enqueueing remains appropriate for resets.

The stress systems iterate all resident components and skip inactive states, for example [`translate_system`](../examples/stress/behaviors.rs#L169). State-based storage avoids repeated structural changes, but retains both component memory and scan cost after use.

Offer a sparse active-entity list for low activity and retain dense query iteration when most components are active. Sparse lists incur entity lookups and need despawn cleanup; they are not universally faster. Adding/removing active-marker components also has structural costs. Do not replace one full scan with `Changed<T>`, which likewise checks matching entities.

Waiting actions can use deadlines or event wakeups. Movement and other continuous behaviors still need their requested update frequency. The orchestration crate should not silently reduce gameplay tick rates.

**3. Remove incidental allocations**

The generic [`[T; N]` decoder](../src/codec/collections.rs#L61) builds a temporary `Vec`, then converts it to an array. The stress `Tint` has three `[f32; 4]` fields, so its activation takes this allocation path three times at source level. Measure optimized allocator traffic, then replace the scratch vector with safe stack construction that preserves early errors and drops initialized elements correctly. Bevy vector/quaternion codecs already use a different path; they should not be counted as affected.

The README's [`Local<BehaviorTransitionBatch>` example](../README.md#L151) passes the batch to commands with `mem::take`. This transfers its allocation away; the local is empty again next update. The stress implementation retains its source buffer but drains into another newly owned command batch. Applying the command also builds a separate dirty-entity list. Once batches exceed their inline capacities, these paths can allocate repeatedly. Retained or recycled queues should keep capacity through both production and consumption.

[`enter_behavior`](../src/behavior.rs#L64) decodes a fresh value before replacing an existing component. Optional `decode_into`/reset support could reuse `Vec` and `String` capacity for resident behaviors, with the current decode-and-replace behavior as the fallback. Preserve fresh snapshot semantics and activation error handling. For `Vec` decoding, reserve only after validating or bounding the requested length.

The crate forbids unsafe code. Packed byte offsets do not justify casting payloads directly to arbitrary Rust types; typed templates or safe codecs are the suitable alternatives.

**4. Move semantic checks to a registration boundary**

Every activation invokes [`try_register_semantic_behavior`](../src/semantics.rs#L36), including after explicit prewarming. It registers/checks the component mapping and checks classification edges; the expensive schema repair is already skipped when classification is present.

Cache successful validation per world, behavior type, and relevant registry revision. Revalidate when mappings/schema change or the registry resource is replaced. A permanent global `TypeId` set is incorrect: component IDs are world-local, and existing tests require registration to repair removed schema and edges.

There is also a dependency mismatch: [`bevy_behaviors/Cargo.toml`](../Cargo.toml#L29) resolves Bevy 0.19 and Git-pinned semantics 0.3. Local properties and semantics use Bevy 0.20 and semantics 0.4. Behaviors therefore does not currently use the local semantics optimizations. These different Bevy versions also cannot share the same ECS component/resource types in one app without migration. An offline, locked dependency-tree inspection confirmed the resolution. Align dependencies before evaluating the combined stack; this audit did not change them.

**5. Reduce transition bookkeeping**

[`apply_transition`](../src/plan.rs#L390) returns `true` for every terminal slot, even when siblings are still running. This queues an orchestration pass that may have nothing to advance. Enqueue when the phase becomes terminal or otherwise requires orchestration. Same-frame deduplication already exists; the benefit is particularly relevant when siblings finish on different frames. Keep immediate failure/error handling intact.

Each transition also performs a linear [`TypeId` slot search](../src/plan.rs#L661). For one to four slots this is likely inexpensive. Wide phases can instead use an activation token containing run ID, phase generation, and slot. Validate the token before direct indexing. Avoid adding a hash map to every small plan.

Current transitions contain only entity, type, and source/destination state. They cannot distinguish a delayed completion from a previous activation of the same type. Phase commands similarly lack run/generation validation. This is especially relevant before introducing asynchronous or reordered queues: generation checks are a prerequisite for that architecture, not merely a lookup optimization. Retain an explicitly scoped compatibility path for existing callers.

**6. Compact shared definitions and reduce repeated composition**

[`PlanDefinition`](../src/plan.rs#L155) embeds four `Arc<[T]>` handles. Every plan clone and queued phase entry/exit clones all four. Put owned arrays inside one `Arc<PlanDefinition>` instead, preserving existing slice getters.

On a 64-bit target, the handle fields alone change from four 16-byte slice handles to one 8-byte handle: a calculated 56-byte reduction per plan instance, or roughly 28 MB for 500,000 instances sharing definitions. This is not a measured total-memory saving: padding, the shared definition allocation, and unique-plan workloads change the result. Reference-count operations per definition clone also fall from four to one.

Plan cloning already shares data. The next architectural step for agents with the same routine but different targets is a shared template plus per-agent parameters. Keep mutable progress in components and bind target/speed/etc. at activation. This avoids constructing a full distinct payload for every agent, but requires an additive parameter-binding API. Typed factories/templates can optionally avoid repeated decoding; `Behavior` currently does not require `Clone`, so a blanket clone-based replacement would change its contract.

[`push_fragment`](../src/plan/builder.rs#L164) copies fragment metadata and bytes into a flat plan. Cognition's acceptance path currently uses it. Shared fragment sequences could reduce repeated plan assembly, at the cost of indirection. Existing contiguous `data()`, `behaviors()`, and `phases()` inspection APIs mean segmented storage requires materialization or an API change. Treat this as a measured extension for frequent replanning, not the first runtime optimization.

**Architecture recommendation**

The target flow is:

```mermaid
flowchart LR
    A[Typed gameplay systems] --> B[Retained producer queues]
    B --> C[Validate and reduce transitions by entity]
    C --> D[Advance ready plan cursors]
    D --> E[Typed activation and exit queues]
    E --> F[Query systems update resident components]
    E --> G[Deferred structural commit]
    F --> H[Publish outcomes at defined boundaries]
    G --> H
```

Behavior derives, phase builders, and ordinary gameplay queries can remain familiar. A registration method can install typed lifecycle systems, while a transition-writer `SystemParam` can hide queue reuse and token handling. These are proposed additions, not existing APIs. Keep automatic fallback registration during migration if the current zero-registration usage must remain supported.

| Alternative | Strength | Main tradeoff |
|---|---|---|
| Optimize the existing command engine | Smallest implementation/API change; captures allocation and idle-scan wins. | Lifecycle bursts retain a substantial serial section. |
| Typed queues plus shared definitions — recommended | Exposes resident lifecycle work to Bevy scheduling; preserves component-based gameplay. | Requires registration, staging, and careful ordering. |
| Shared templates/fragment graphs plus bindings | Reduces memory and build work for repeated routines or replanning. | Binding and inspection complexity; does not itself fix serial lifecycle processing. |
| Separate entities for active behavior jobs | Inactive jobs need not be scanned; active work groups naturally by type. | Owner joins, structural churn, and substantial query/API changes. |
| Generated state machines for fixed routines | Can remove dynamic plan dispatch and payload decoding. | Less flexible runtime composition; suitable for selected hot routines. |

Parallel activation must preserve per-entity entry ordering, reverse cleanup after partial failure, terminal/error precedence, and at-most-once outcomes per run. No user system should observe a partially committed failed phase. Preserve state-based persistence, composition-based removal, and the established cancellation/phase timing. Different types can run concurrently only when their actual component/resource accesses are compatible.

**Benchmark corrections and acceptance criteria**

The current [`stress` harness](../benches/stress.rs) defaults to 1,024 entities, eight phases, and one to four state-based behaviors per phase. Its four behavior systems have independent output components, but the harness does not control worker count or compare executors. It cannot establish scaling at 100,000–500,000 entities or wide phases.

Its activation/update closures take an `App` by value and return unit, so application/world destruction occurs inside the timed closure. “Activation only” also runs a full update, including gameplay systems. Cancellation includes a query creation and validation scan. The steady-state sample is 32 updates plus teardown, not one frame. Use `iter_batched_ref` or return owned state for untimed disposal, separate lifecycle timing from full-update timing, and move correctness scans outside measured work. Wire Criterion argument handling too: the current custom main does not call `configure_from_args`.

Measure a focused matrix rather than every combination:

- 100,000, 300,000, and 500,000 entities; one/four/sixteen/sixty-four distinct behaviors per phase.
- Idle, sparse, and fully active populations; staggered completions versus synchronized bursts.
- One controlled worker versus several workers, with both independent behavior types and one type over many entities.
- State-based and composition-based policies; cold insertion versus preloaded resident components.
- Shared cloned definitions versus unique plans; fixed-size versus allocation-bearing payloads.
- Separate admission, gameplay ticks, transition reduction, activation/exit, cancellation, and fragment assembly.

Report time per update, completions/activations processed, allocation counts, and memory per entity/unique definition. Include active fraction and phase duration with every result. Extend the existing lifecycle tests with delayed-token, despawn/reset, queue-reuse, and parallel ordering/error cases before accepting the architectural changes.

Implement the small allocation/admission/bookkeeping improvements first against corrected baselines, then introduce typed lifecycle queues. Use the results to decide whether shared parameterized templates or separate job entities justify their extra complexity.
