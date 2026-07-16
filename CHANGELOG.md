# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Added default semantic identity integration for behaviors, including derive-generated `SemanticComponent` implementations and stable `Kind` metadata in plans.
- Added automatic world-local `Kind`/`ComponentId` registration on first phase entry and complete behavior prewarming extensions.
- Added a namespaced compile-time behavior ontology, bulk schema registration, Cartesian policy classification, and automatic type/policy edges.
- Added semantic registration failures to the recoverable plan failure model.
- Made stress-demo phases duration-normalized and visibly active, with linear tint interpolation and truthful plan/behavior activity counters.

### Changed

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

[Unreleased]: https://github.com/8th-Boundary/bevy_behaviors/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/8th-Boundary/bevy_behaviors/releases/tag/v0.1.0
