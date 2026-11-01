Bevy 0.20 performance comparison — 2026-10-31

For the subsequent optimization round, including regressions, see
[round-two results](performance-results-round-2.md).

Both versions below use Bevy 0.20 and local semantics 0.4. The baseline is behavior runtime `03e04666f525`, migrated to those dependencies and measured with the corrected harness. Windows x64, Rust 1.97.1, 24 logical processors visible. Times are Criterion point estimates; lower is better. Results depend on the workload and machine.

| Workload | Before | After | Change |
| --- | ---: | ---: | ---: |
| 500,000 waiting plans, one behavior each, no gameplay systems | 154.3 µs/update | 14.7 µs/update | 90% less time |
| 100,000 entities, four phases, 1–4 behaviors/phase, 32 full updates, four workers | 66.68 ms | 60.33 ms | 10% less time |
| Same 100,000 entities, first full update, four workers | 79.05 ms | 75.31 ms | 5% less time |
| 10,000 entities, build unique four-phase plans | 11.44 ms | 10.99 ms | 4% less time |
| 10,000 entities, spawn prepared plans | 541 µs | 428 µs | 21% less time |
| 10,000 entities, cancel all active plans | 1.81 ms | 1.54 ms | 15% less time |
| 10,000 entities, four phases, 32 full updates | 6.86 ms | 7.03 ms | Within noise threshold |
| Construct benchmark app | 504 µs | 516 µs | Within noise threshold |

The 100,000-entity stress fixture uses four behavior types and a distinct plan per entity. After its first update, the current phases contain 250,469 slots, of which 247,903 are still active. Each full update also runs the behavior gameplay systems; the 32-update result is approximately 2.08 ms/update before and 1.89 ms/update after, averaged over the sample. Some behaviors finish and plans advance during those updates. The 10,000-entity results use the default worker configuration.

The waiting-plan fixture shares one immutable plan definition among 500,000 entities, with no gameplay systems or completions in the measured update. `size_of::<Plan>()` fell from 136 to 80 bytes on this target: 56 bytes per entity, or 28 MB across 500,000 plan components. That is component storage only; it excludes definitions, other components, and allocator overhead.

For the **opt-in typed lifecycle** path, the fixture preloads all four behavior component types on each of 100,000 entities, then activates exactly one randomly selected type per entity in a single phase. A first full update, including gameplay, took 16.75 ms on the existing lifecycle path and 11.78 ms with typed lifecycle registration on four workers: 30% less time. With typed lifecycle registration, one worker took 15.22 ms and four took 11.44 ms in a separate comparison: 25% less time. After the first update, 98,851 slots remain active and 1,149 plans have completed and reset. These are burst activation timings, not a required cost every frame.

The typed lifecycle path currently handles single-behavior, state-based phases; missing components are inserted through deferred commands. Multi-behavior phases, composition-based behavior, phase exits, and legacy transition batches retain the ordered world-command path. The sparse active set and typed lifecycle are opt-in; benchmark them against dense queries and the default lifecycle for your game.

The stress harness excludes setup, validation, and teardown from activation/update/cancellation timings. Build and spawn timings also exclude teardown. Samples use 10 measurements and 0.5 s warmup; the idle benchmark uses 20 measurements. The app-construction and 10,000-entity steady-update differences above fell within Criterion's noise threshold; no improvement is claimed for them.

From the workspace root, for example:

```powershell
$env:BEHAVIORS_BENCH_THREADS = '4'
$env:BEHAVIORS_BENCH_FILTER = 'behaviors_first_activation_preloaded'
$env:BEHAVIORS_BENCH_TYPED_LIFECYCLE = '1'
cargo bench -p bevy_behaviors --bench stress -- --entities 100000 --phases 1 --min 1 --max 1

$env:BEHAVIORS_BENCH_ENTITIES = '500000'
cargo bench -p bevy_behaviors --bench idle
```

Use `BEHAVIORS_BENCH_SAVE_BASELINE` and `BEHAVIORS_BENCH_COMPARE_BASELINE` to save and compare Criterion baselines, and `BEHAVIORS_BENCH_DESCRIBE=1` to print the active-slot counts after the first update. Set `BEHAVIORS_BENCH_PRELOADED=1` with the describe mode to inspect the preloaded fixture. Raw output and Criterion samples from this run are under the local `target` directory.
