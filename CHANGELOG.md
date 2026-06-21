# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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

[Unreleased]: https://github.com/8th-Boundary/bevy_behaviors/commits/HEAD
