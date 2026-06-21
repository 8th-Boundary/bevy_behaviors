# Contributing

Contributions and issue reports are welcome.

## Before Opening a Pull Request

Run the release checks from the repository root:

```text
cargo fmt -p bevy_behaviors -- --check
cargo fmt --manifest-path bevy_behaviors/bevy_behaviors_derive/Cargo.toml -- --check
cargo test -p bevy_behaviors --all-features
cargo check -p bevy_behaviors --examples --all-features
cargo check -p bevy_behaviors --benches --all-features
cargo check -p bevy_behaviors --no-default-features --all-targets
cargo clippy -p bevy_behaviors --all-targets --all-features -- -D warnings
cargo clippy --manifest-path bevy_behaviors/bevy_behaviors_derive/Cargo.toml -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc -p bevy_behaviors --all-features --no-deps
```

Changes to runtime orchestration, allocation behavior, or packed data layout
should also run the relevant Criterion benchmarks:

```text
cargo bench -p bevy_behaviors --bench stress
```

## Design Expectations

- Keep behavior logic in user-owned Bevy systems.
- Avoid reflection and serialization work in the steady-state runtime path.
- Preserve fallible codec and runtime error handling.
- Add focused regression coverage for lifecycle or scheduling changes.
- Update `spec.md` when changing normative behavior.
- Update `summary.md` and `README.md` when changing developer-facing usage.

## Pull Requests

Keep changes focused and describe:

- the behavior being changed
- compatibility or migration impact
- tests and benchmarks run
- any remaining risk

Unless explicitly stated otherwise, contributions are licensed under the same
MIT terms as the project.
