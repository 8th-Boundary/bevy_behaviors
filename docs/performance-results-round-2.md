# Performance results: round two

Windows x64, Rust 1.97.1. Criterion point estimates; setup, verification, and teardown are excluded. Timings include complete app updates, including the stated gameplay work. They are not guarantees for a particular game.

| Workload | Comparison | Result |
|---|---|---:|
| 500,000 tracked active behaviors, no gameplay work or transitions | An explicit full active-set reconciliation each update vs event-driven maintenance | 1.039 ms → 15.2 µs/update, 98.5% less |
| 500,000 waiting plans, no gameplay systems or active tracking | Previous vs current idle runtime | 14.16 → 14.49 µs/update; no statistically significant change |
| 100,000 entities, one phase of two behaviors, four types, all components resident, prewarmed semantics, four workers | Ordered world lifecycle vs registered typed pairs; first full update | 24.12 → 21.72 ms, 9.9% less |
| 100,000 entities, one behavior each, 256 synthetic integer operations per behavior, all finish in one update | Parallel gameplay producer with one vs four workers; serial orchestration | 21.08 → 11.45 ms, 45.1% less |
| 100,000 entities, four phases with 1–4 behaviors each, four workers | Previous runtime vs this runtime, 32 full updates | 58.99 → 61.20 ms total; within Criterion's noise threshold |
| 100,000 entities, one behavior per plan from four types, all components resident, four workers | Previous vs current typed lifecycle, first full update | 11.77 → 11.61 ms; no statistically significant change |

The active-set comparison adds a reconciliation system to the current runtime to reproduce the old per-entity scan; it is not a measurement of the original binary. These 500,000 behaviors stay active but no gameplay system runs them. The pair result compares two paths in the new runtime. The mixed workload compares against the preserved pre-change benchmark binary and includes gameplay, phase changes, and plan restarts. It is about 1.84 → 1.91 ms/update on average. An earlier version regressed by about 15%; keeping wide-slot indexing out of the small-phase transition path removed most of that difference.

The synthetic integer loop demonstrates concurrent work for one behavior type; it is not an AI planning benchmark. For very cheap one-type behavior, enabling parallel driving, activation, and reduction added substantial grouping and scheduling cost: at 100,000 entities, four workers took 9.97 ms to activate and 15.85 ms to complete, versus 6.14 and 7.76 ms with one worker. Parallel orchestration is therefore disabled by default; gameplay systems can still use the parallel writer independently.

On this target, `Plan` is 72 bytes, down from 80; 500,000 plan components save approximately 4 MB. A pending transition is 32 bytes, down from 72; capacity for 500,000 transitions saves approximately 20 MB. These figures exclude definitions, components, allocator overhead, and retained worker-local buffers. Optional compact runtime tables share type operations within each definition; their memory/performance tradeoff has not yet been benchmarked.

The typed fast path covers single-behavior state-based phases and explicitly registered two-behavior state-based pairs. Other phase widths, composition-based behavior, and structural operations retain ordered world-command fallbacks. Optional parallel driving and reduction partition work by entity; reducers for different behavior types still serialize. Parallel driving can reorder deferred commands across entities. Sparse tracking requires terminal transitions to be reported, or an explicit `reconcile` after unreported state changes.

The first implementation used Bevy 0.20's `par_iter_many_unique_mut` for large batches. Its current entity-list collection has quadratic behavior, producing severe regressions, so the optional parallel path instead uses dense parallel iteration and is gated by activity density.

Reproduce the focused tests from the workspace root:

```powershell
$env:BEHAVIORS_BENCH_ENTITIES = '500000'
$env:BEHAVIORS_BENCH_TRACK_ACTIVE = '1'
cargo bench -p bevy_behaviors --bench idle

$env:BEHAVIORS_BENCH_ENTITIES = '100000'
$env:BEHAVIORS_BENCH_THREADS = '4'
$env:BEHAVIORS_BENCH_PARALLEL_PRODUCER = '1'
$env:BEHAVIORS_BENCH_WORK = '256'
cargo bench -p bevy_behaviors --bench burst
```

Set `BEHAVIORS_BENCH_RECONCILE=1` for the active-set scan. Set `BEHAVIORS_BENCH_PARALLEL_ORCHESTRATION=1` to test parallel lifecycle/reduction. The stress benchmark accepts `BEHAVIORS_BENCH_PREWARM=1` and `BEHAVIORS_BENCH_TYPED_PAIRS=1` for the pair comparison. Use the save/compare baseline environment variables described in [the previous results](performance-results.md); run controlled comparisons in separate processes and clear unrelated environment variables.
