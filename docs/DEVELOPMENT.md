# Development and CI

[Documentation](README.md) · [Getting started](GETTING-STARTED.md) · [日本語](ja/DEVELOPMENT.md)

## Local checks

The [Rust crate](../Cargo.toml) uses only the standard library by default. Start with a [focused test](TESTING.md) such as `cargo test --test cli` or `cargo test --lib bus::` before and after the change.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

[Install SDL2](GETTING-STARTED.md#play) for the desktop checks:

```sh
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace --all-features
```

Add `--release` to either test command to check optimized builds. To apply formatting, run `cargo fmt --all`.

## Implementation boundaries

- Keep argument handling and diagnostics in the [CLI](../src/main.rs), pacing and devices in the [SDL frontend](../src/window.rs), and emulated behavior in the [library](../src/lib.rs).
- CPU accesses and waits advance the [shared clock](ARCHITECTURE.md#instructions-and-time). Do not apply the elapsed time again in a device or the frontend.
- Test individual hardware rules next to their implementation. Put ROM, cross-device and CLI checks in [integration tests](../tests/). For a bug fix, start with a small case that reproduces the failure.

## Documentation

Write the primary guide in English under `docs/` and keep its Japanese counterpart in `docs/ja/` with the same filename. Link the two pages to each other, and update both [English](README.md) and [Japanese](ja/README.md) indexes when adding a guide. Keep commands, warnings and verification limits consistent across languages.

## CI

| Workflow | When and what it checks |
| --- | --- |
| [Rust](../.github/workflows/rust.yml) | Push to `main` and pull requests. Stable Rust formatting, all-feature Clippy and tests, then a default build that inspects every bundled ROM. Inspection does not execute a game. |
| [CodeQL](../.github/workflows/codeql-analysis.yml) | Push to `main`, pull requests and weekly. Analyzes Rust and GitHub Actions. |
| [Dependency Review](../.github/workflows/dependency-review.yml) | Dependency changes in pull requests. |

[Contributing and reporting issues](../CONTRIBUTING.md)
