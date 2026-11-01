Performance audit, round two — 2026-10-31

This is the pre-implementation audit. See [round-two results](performance-results-round-2.md)
for the implemented paths, measured changes, and remaining limits.

There is more headroom. Keep the component-and-phase API, but finish moving lifecycle work into typed systems and parallelize large batches by entity. The previous work improved idle admission and activation across different types; it did not make a large batch of one type parallel or remove the serial lifecycle path for multi-behavior phases.

This audit inspected the current Bevy 0.20 implementation, existing benchmark logs, and the installed Bevy sources. No new timing benchmarks or runtime changes were made. A small Rust layout probe confirmed the sizes below. Priorities describe likely opportunities, not measured speedup promises.

| Priority | Remaining work | Most relevant workload |
|---|---|---|
| 1 | Batch typed exits and extend typed entry beyond single-behavior phases | Frequent phase changes, several concurrent behaviors per entity |
| 2 | Add parallel producers and entity-grouped reduction/activation | Hundreds of thousands of entities using the same behavior |
| 3 | Move validation and dispatch setup out of individual activations | Cold activation bursts and default lifecycle execution |
| 4 | Maintain active sets from changes rather than rescanning them | Large populations of waiting or sparsely active behaviors |
| 5 | Compact transition records and runtime IDs; avoid repeated slot searches | Completion bursts, wide phases, retained queue memory |
| 6 | Share plan topology independently of per-agent payloads | Replanning and repeated routines with different targets |
| 7 | Make allocation reuse available to derived collection-bearing behaviors | Frequently restarted behaviors containing paths, strings, or lists |

**1. Finish typed lifecycle coverage**

[`queue_phase_enter`](../src/plan.rs#L670) dispatches to typed systems only when `phase.len() == 1`, the behavior is state-based, and its lifecycle was registered. Every wider phase uses `ApplyPhaseEnter`. [`queue_phase_exit`](../src/plan.rs#L734) always queues a world command, including for preloaded state-based components. Thus typed entry does not yet provide a typed full execution cycle.

Extend the resident path to typed exits first, then multi-behavior entry. Keep explicit exit-before-next-entry ordering, especially when consecutive phases reuse the same component type. Missing-component entry currently returns to a world closure that performs validation and decoding there; decode into a prepared typed value before the structural commit where its semantics permit that.

Multi-behavior activation needs coordinated failure handling. Do not simply run every slot independently: preserve per-entity entry order, reverse rollback, stale-run checks, and visibility after `Activate`/`Advance`. Ordered slot stages can batch independent entities while maintaining those rules. An optional generated typed phase bundle is another experiment for common combinations. Retain the ordered fallback for combinations whose component hooks or custom lifecycle operations require it. Structural hooks must not observe a different insertion sequence accidentally.

Expected benefit: less serial work during activation, completion, cancellation, and repeated phase changes. This does not accelerate gameplay math on already-running behaviors.

**2. Parallelize large entity batches, not just different types**

[`BehaviorTransitionWriter<T>`](../src/transitions.rs#L43) owns `ResMut<TransitionQueue<T>>`. Different types can produce concurrently, but producers of the same type conflict. Its mutable `push` API cannot directly be shared across a parallel query closure. [`process_enters<T>`](../src/lifecycle.rs#L155) also processes its entire request list serially. Its mutex is per type, not global; replacing that mutex alone would not parallelize the loop.

All [`reduce_transitions<T>`](../src/transitions.rs#L96) systems request `Query<&mut Plan>` and `ResMut<PlanWorkQueue>`, so their reductions serialize even for different types. [`process_plan_queue`](../src/plugin.rs#L183) is another serial entity loop. A hundred thousand completions still converge on these stages.

Add a parallel producer interface backed by retained worker-local vectors, then merge at the established finalization boundary. Bevy 0.20 already provides `for_each_init` and `bevy_utils::Parallel`; use capacity-preserving merging (`drain_into`, or explicit vector drains), since its generic `drain` takes the stored vectors away. This can remain an additive writer API.

Group transitions by entity, preserve each entity's event order, and process distinct plans in parallel. Merge work items, errors, and outcomes once afterward. Preserve cancellation ordering and the existing failure/error rules; arbitrary worker arrival order must not decide a run's result. Keep run-ID allocation and message publication at a controlled boundary.

The installed Bevy query API includes `par_iter_many_unique_mut`, which can process a deduplicated entity set without scanning every plan. It collects an internal entity list, so include that allocation/copy cost in the comparison. Compare sparse queued iteration against dense `par_iter_mut` only at high activity. Small batches should remain serial.

Apply the same approach to typed entry: detach/swap a retained queue under a short lock, deduplicate/validate requests, process independent resident components in parallel, and merge active-set updates and structural commands afterward. Avoid replacing the current serial loop with per-entity locking.

**3. Validate once per lifecycle wave and bind dispatch once**

Every nonempty typed batch still queues an exclusive validation command in [`validate<T>`](../src/lifecycle.rs#L124). If a component is missing, its deferred entry then calls [`enter_behavior<T>`](../src/behavior.rs#L80), which validates again per entity. The default multi-behavior path also validates each individual entry.

Even a semantic-cache hit in [`try_register_semantic_behavior`](../src/semantics.rs#L48) performs resource/mapping lookups and calls `Semantics::snapshot()`. The current semantics implementation obtains a snapshot-cache read lock and clones its `Arc`; the successful hit is not just an integer comparison.

Validate each needed type once at the lifecycle boundary. Use the existing `SemanticReader` cache for ordinary read-only validation; queue exclusive registration/repair only when required. Recheck mappings and snapshot identity when the registry changes or is replaced. A version number alone is insufficient for resource replacement. This can be implemented within behaviors using the existing semantics APIs.

Bind type dispatch to dense, world-local entries once, rather than repeatedly hashing `TypeId` in `LifecycleRegistry::contains`, `LifecycleBatches::push`, and `flush`. Keep world-local IDs out of movable plan definitions. Reuse buffers by swapping/draining; the current `append` retains capacity in both staging and destination vectors and copies requests between them.

Each registered lifecycle type also adds four always-scheduled systems: validation and entry in both PreUpdate and PostUpdate. Empty queues still take locks. Benchmark an active-type dispatch list or gated lifecycle stage for many registered types; adding one condition per system still has a scheduler cost. Registration count needs its own idle benchmark.

**4. Remove the second active-entity scan**

[`prune_active<T>`](../src/active.rs#L84) looks up every tracked entity each PostUpdate. Sparse gameplay iteration then performs its own entity lookups. At 500,000 tracked instances of one type, cleanup alone makes 500,000 lookup attempts per update, even without any changes. This is separate from the idle-plan scan already removed.

Track terminal transitions as removals, retain lifecycle insert/exit maintenance, and use removal events for external component removal/despawn. Process remove-and-reinsert cases against the current run/component before dropping a newly active entry. Unreported state mutations currently get discovered by the scan; preserve that compatibility through an explicit reconciliation mode, or document a stricter transition-reporting contract for the faster mode.

Expose the tracked entities in a form compatible with safe unique parallel iteration. Keep dense query iteration available when most resident components are active: sparse entity lookup and hashing are not automatically faster. Also replace the insert path's `contains_key` plus `insert` with a single map-entry lookup.

**5. Shrink queue records and runtime identity storage**

The layout probe against the current default-feature release library reported:

| Type | Bytes on this Windows x64 build |
|---|---:|
| `Plan` | 80 |
| `BehaviorTransition` | 32 |
| `BehaviorTransitionToken` | 32 |
| `Option<BehaviorTransitionToken>` | 40 |
| Reproduction of private `PendingTransition` field layout | 72 |
| `Option<PlanRunId>` | 16 |
| `Option<NonZeroU64>` | 8 |

[`PendingTransition`](../src/transitions.rs#L17) stores a general transition plus an optional general token in a queue whose behavior type is already known. Ordinary unguarded pushes therefore carry space for a token and redundant type identity. A capacity of 500,000 records is **36 MB of element storage**, excluding allocator overhead; retained capacity can keep this allocation after the burst.

Use a compact typed internal record and validate token type at submission. Preserve the order of guarded and unguarded submissions if separating their storage. Make the privately constructed run ID nonzero to shrink its optional representation. The measured eight-byte field difference corresponds to 4 MB across 500,000 instances, but remeasure the resulting whole `Plan` layout before claiming that component saving.

The default transition path still linearly searches the phase by type. Capturing a token also performs that search in [`transition_token`](../src/plan.rs#L410). Capture tokens once at activation and retain them for delayed work; repeatedly obtaining one per report does not eliminate the lookup. For wide phases, evaluate a shared per-definition type-to-slot index with a small-phase linear fallback. Do not allocate a map per entity.

**6. Separate shared topology from agent-specific bytes**

The single `Arc<PlanDefinition>` is useful, but [`behavior_bytes_mut`](../src/plan.rs#L372) calls `Arc::make_mut` on a definition containing boxed phase, behavior, and runtime arrays. When shared, editing one payload first clones those metadata arrays, then copies the payload if needed. Different targets can therefore defeat metadata sharing even when the routine's structure is identical.

Put immutable topology/runtime metadata behind a shared inner handle and keep payload copy-on-write separate. This preserves the existing slice inspection and byte-mutation APIs. Subsequently offer reusable templates with per-agent bindings for common routines; no automatic interning of every unique randomized plan is needed.

Metadata matters at the requested scale: `BehaviorEntry` measures 32 bytes, and the runtime table stores two function pointers plus a policy flag per slot (24 bytes with this target's layout). At 500,000 **unique** plans with four phases of four behaviors each, those two arrays alone account for approximately **448 MB**, before payloads, phase arrays, component rows, and allocation overhead. This is a calculated workload illustration, not measured process memory. Cloned definitions already share these arrays.

Deduplicating runtime operations by behavior type and sharing topology are better first steps than shrinking useful public metadata. [`push_fragment`](../src/plan/builder.rs#L164) also copies all fragment bytes and metadata; consider a reusable assembly buffer or cached composition before introducing segmented storage that complicates `data()`'s contiguous-slice contract.

**7. Extend collection allocation reuse to the derive path**

`Behavior::decode_into` allows manual reuse, but the [derive implementation](../bevy_behaviors_derive/src/lib.rs#L228) only generates `decode`, so derived behaviors still use decode-and-replace. The [`Vec<T>` codec](../src/codec/collections.rs#L122) starts from `Vec::new` and pushes, and `String` decoding allocates a new byte vector. Fixed-size array decoding was already improved and is not the remaining problem here.

Add an opt-in transactional reset path for built-in collection fields, with retained per-type scratch where useful. Validate lengths and all fallible fields before modifying a resident behavior; `decode_into` promises to leave it unchanged on failure. Arbitrary custom codecs cannot safely be decoded twice under an assumption that they are pure. Retain the current fallback for them. Bound reservations using validated input rather than trusting encoded collection counts.

Compare allocation counts as well as time. The existing four scalar/math stress behaviors cannot show the benefit for an AI path buffer or action-argument list.

**Architecture and measurement decision**

Recommended flow: typed gameplay producers → retained worker buffers → reduction grouped by entity → plan advancement → typed exit/entry stages → structural commit and outcomes. Keep the builders, derives, components, and schedule boundaries. A wholesale interpreter or separate job-entity architecture would add migration and owner-lookup costs before these existing bottlenecks are addressed.

The [existing results](performance-results.md) remain the baseline: about 1.89 ms/update averaged over 32 updates for 100,000 entities with four phases and 1–4 behaviors per phase; 14.7 µs/update for 500,000 waiting plans without gameplay; and 11.78 ms for a burst first update of 100,000 preloaded single-behavior plans on four workers. They do not establish 500,000 continuously ticking behaviors, same-type parallel scaling, or the cost of many registered types. The typed one-versus-four-worker comparison is a whole first update with four different types, not an isolated reducer or same-type benchmark.

Use these focused comparisons before accepting each change:

| Case | Controlled workload and measurement |
|---|---|
| Same-type scaling | 100,000 and 500,000 entities, one resident behavior each; 1/4/8 workers; separate gameplay, activation, and completion bursts |
| Wider phase lifecycle | 100,000 entities, 4 and 16 distinct behaviors per phase, four phases; preloaded versus missing components; entry and exit separately |
| Transition pressure | 100,000 plans, 1 and 16 slots; 1% versus 100% of plans completing per update; stale/duplicate reports tested separately |
| Sparse activity | 500,000 resident components, 0.1%/1%/10%/100% active; compare dense iteration, current sparse tracking, and event-driven maintenance |
| Registration overhead | 500,000 waiting plans, no completions; 0/4/64 lifecycle types registered |
| Memory and replanning | 100,000 and 500,000 entities; unique plans, clones, and shared topology with unique parameters; measure build, byte patching, fragment assembly, and retained queue capacity |
| Collection reset | 100,000 resident behaviors with 32/256-element paths; repeated activation, allocations, and malformed-payload rollback |

Report transitions/activations per update, active population, phase width, worker count, and bytes/allocations alongside timing. Include p95/p99 update latency for burst-sensitive cases rather than treating a Criterion mean as a frame-time guarantee. Keep setup and teardown excluded and compare complete updates as well as isolated stages. Do not combine projected gains from different workloads.

Start with typed exits and the large single-type pipeline. Implement the smaller record-layout and metadata-sharing changes alongside those, then use the measurements to prioritize the remaining work. No cross-repository changes are required for this first round.
