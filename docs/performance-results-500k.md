# 500,000-agent scaling results

Windows x64, release build, same machine for all comparisons. These are synthetic
full-app updates, not complete game frames. The continuous workload has 500,000
agents, one resident running behavior and one phase each, shared plan metadata,
distinct payloads, and eight simple integer operations per behavior per update.
Terminal plans are reset and reactivated outside the timed update. Each result is
30 updates; with 30 samples the reported p99 is the slowest sample and is not a
reliable production tail estimate.

| Completion per update | Workers | Median | p95 | p99 |
|---|---:|---:|---:|---:|
| 0% (0) | 1 | 1.28 ms | 1.50 ms | 1.71 ms |
| 0% (0) | 4 | 0.64 ms | 0.73 ms | 0.77 ms |
| 0% (0) | 8 | 0.62 ms | 0.71 ms | 0.72 ms |
| 1% (5,000) | 1 | 1.81 ms | 1.99 ms | 4.62 ms |
| 1% (5,000) | 4 | 1.12 ms | 1.82 ms | 4.26 ms |
| 1% (5,000) | 8 | 1.06 ms | 1.33 ms | 4.12 ms |
| 100% (500,000) | 1 | 25.66 ms | 30.32 ms | 44.74 ms |
| 100% (500,000) | 4 | 24.58 ms | 29.95 ms | 40.76 ms |
| 100% (500,000) | 8 | 25.37 ms | 30.78 ms | 44.56 ms |

These use the default serial orchestration and parallel gameplay query. On four
workers before this work, the same cases had medians of 0.63, 1.27, and 26.20 ms
respectively. These short runs are directional rather than statistically robust;
the full completion burst still exceeds 16.67 ms before the rest of the game.

With the optional parallel orchestration enabled, the four-worker 100% completion
median went from **44.02 ms to 27.80 ms** (about 37% less). The new parallel path
is still slower than the 24.58 ms default serial path for this cheap workload.
The before run had 20 samples and the after run 30.

For 500,000 agents, two resident behaviors per phase, both completing, four
workers, and eight integer operations per behavior, default reduction took
**53.06 ms** median. The opt-in unified reduction took **59.45 ms** with serial
orchestration. With parallel orchestration, ordinary reducers took 53.53 ms and
unified reduction took 88.11 ms. Unified reduction remains opt-in; the measured
workload does not justify enabling it.

For 100,000 agents activating three preloaded state-based behaviors, with
semantics prewarmed and no gameplay system, Criterion measured the ordered
world fallback at **20.05 ms** and the registered typed triple at **8.94 ms**
(55% less). The measurements include the first complete activation update;
setup and teardown are excluded. Phases of four or more, composition behaviors,
and structural operations still use the ordered fallback.

The decision scheduler, with 500,000 scheduled agents distributed over six
updates, processed and rescheduled about 83,333 wakeups per update in **1.61 ms
median, 1.78 ms p95, and 1.81 ms p99** over 60 updates. No decision or gameplay
work ran. Producers must signal relevant changes themselves, and timer/ready
work and decisions consume additional time in a real game.

Reproduce from the workspace root:

```powershell
$env:BEHAVIORS_BENCH_ENTITIES = '500000'
$env:BEHAVIORS_BENCH_THREADS = '4'
$env:BEHAVIORS_BENCH_PERCENT = '1' # 0, 1, or 100
$env:BEHAVIORS_BENCH_WORK = '8'
cargo bench -p bevy_behaviors --bench continuous
cargo bench -p bevy_behaviors --bench decisions
```

Set `BEHAVIORS_BENCH_TWO_TYPES=1` for the two-behavior case,
`BEHAVIORS_BENCH_PARALLEL_ORCHESTRATION=1` for parallel orchestration, and
`BEHAVIORS_BENCH_UNIFIED=1` for unified reduction. Clear those variables between
cases. Run `cargo bench -p bevy_behaviors --bench triple` with and without
`BEHAVIORS_BENCH_TYPED_TRIPLE=1` for the typed comparison.
