# Changelog

## Unreleased - workspace Bevy 0.20

- Workspace source targets Bevy 0.20; this entry does not change the compatibility of previously published releases. The stable-ID dependency now resolves to the workspace source.


All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Added event-driven and staggered decision wakeups, typed three-behavior
  lifecycle batches, and opt-in entity-grouped cross-type reduction.
- Added worker-local parallel transition producers, configurable parallel
  orchestration, typed two-behavior lifecycle batches, template bindings, and
  optional compact per-type runtime operations.
- Added opt-in transactional reuse of `String` and primitive vector fields in
  derived behaviors.
- Added retained per-type transition queues, stale-safe transition tokens,
  opt-in typed lifecycle processing, sparse active tracking, and a reusable
  `Behavior::decode_into` hook.
- Added distinct expected gameplay failure across `BehaviorState`,
  `PhaseStatus`, `PlanState`, and `PlanOutcome`.
- Added composable packed `PlanFragment` and `PlanFragmentBuilder` support.
- Added a `StableId` field codec behind the default `stable_id` feature.

### Changed

- Reduced dense transition grouping and parallel plan-driving overhead.
- Active tracking now uses reported transitions and removal events; callers
  changing state without reporting it must explicitly reconcile the set.
- Updated development compatibility to Bevy 0.20 and the sibling
  `bevy_semantics` 0.4 crate.
- Reduced idle admission scans, shared plan memory, allocation during fixed
  array decoding, and repeated semantic registration work.
- Internal codec, registration, validation, and controller errors now use
  `PlanError` and `PlanErrorQueue`.
- `BehaviorState::Error` reports a diagnosable internal execution error;
  behaviors use `BehaviorState::Failure` for expected world-level failure.
- Behavior derives now implement both `SemanticType` and `SemanticComponent`.

### Removed

- Renamed `PlanFailure` and `PlanFailureQueue` to remove ambiguity with expected
  gameplay failure.

## [0.2.0] - 2026-07-19

### Added

- Added first-class external plan cancellation with optional stale-safe `PlanRunId` targeting.
- Added multi-reader `PlanOutcome` broadcasts for success, cancellation, and error terminals.
- Added runtime-local plan-run identity that refreshes after clone or reset.
- Added cancellation lifecycle tests, a headless cancellation example, and stress benchmark coverage for current-run and targeted-run requests.
- Added default semantic identity integration for behaviors, including derive-generated `SemanticComponent` implementations and stable `Kind` metadata in plans.
- Added automatic world-local `Kind`/`ComponentId` registration on first phase entry and complete behavior prewarming extensions.
- Added a namespaced compile-time behavior ontology, bulk schema registration, Cartesian policy classification, and automatic type/policy edges.
- Added semantic registration failures to the recoverable plan failure model.
- Made stress-demo phases duration-normalized and visibly active, with linear tint interpolation and truthful plan/behavior activity counters.

### Changed

- Added `BehaviorsSet::Control` between finalization and advancement so external cancellation has deterministic same-frame ordering.
- Git consumers now resolve `bevy_semantics 0.3.0` from a pinned upstream revision instead of requiring a sibling checkout.
- Phase-entry failures now unwind exactly the behaviors that entered instead of exiting the whole phase twice.
- `TypeId` remains in plan metadata alongside `Kind`; world-local `ComponentId` values are never stored in plans.
- Updated the semantic integration to `bevy_semantics 0.3.0`.

## [0.1.0] - 2026-06-21

### Added

- Packed, entity-owned behavior plans and phase orchestration.
- State-based and composition-based activation policies.
- Fallible field codecs and `#[derive(Behavior)]`.
- Batched transitions, completion queues, and runtime failure reporting.
- Basic and stress examples, Criterion benchmarks, and lifecycle tests.

### Changed

- Updated Bevy compatibility to `0.19.x` and MSRV to Rust `1.95.0`.
- Migrated examples and benchmarks to Bevy 0.19 command, render asset, light,
  and UI text APIs.
- Clarified transition reporting so terminal behavior transitions are required
  and active-to-active transitions are optional.
- Stopped encoding derived `#[behavior_state]` fields into baked payloads.

[Unreleased]: https://github.com/8th-Boundary/bevy_behaviors/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/8th-Boundary/bevy_behaviors/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/8th-Boundary/bevy_behaviors/releases/tag/v0.1.0
