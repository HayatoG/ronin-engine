# Contributing to Ronin Forge and Ronin Engine

Work from a full source checkout. The local binary package contains examples and documentation. It omits Cargo workspaces, development tools and integration projects. Read [the license terms](LICENSE-STATUS.md) before bringing in assets or dependencies. For a possible security issue, use the [private reporting procedure](SECURITY.md).

## Permission to contribute

By submitting an original contribution for inclusion, you agree to offer it under both [MIT](LICENSE-MIT) and [Apache-2.0](LICENSE-APACHE) so recipients may choose either. You retain your rights. Submit only work you are authorized to contribute. Identify third-party code, data, fonts or assets separately with the source, exact revision, license, notices and redistribution conditions. Flag any different terms before review.

## Set up a development checkout

Run these commands at the Forge repository root. Rustup selects Rust 1.98.1, rustfmt and Clippy through `rust-toolchain.toml`. The external asset validation job uses Node.js 26.15.1 and the npm lockfile in `tools/validator`. The first dependency fetch can require network access.

```sh
rustup show active-toolchain
cargo fetch --locked
cargo fetch --locked --manifest-path integrations/consumer-rust/Cargo.toml
npm ci --prefix tools/validator --ignore-scripts --no-audit
cargo build --locked -p ronin-cli
cargo xtask fixtures
cargo xtask check-schemas
```

Cargo commands below use the checked-in lockfiles. With a populated cache, set `CARGO_NET_OFFLINE=true` and use `npm ci --offline --prefix tools/validator --ignore-scripts --no-audit` for the validator. The local Forge executable needs neither Node nor npm. To reproduce the checksum walkthrough with Rust tooling, install the separate utility with `cargo install --locked --version 1.8.9 b3sum`.

## Choose the narrowest change

- Start a bug fix with a failing regression test. Put synthetic assets in the independent fixture generator. Keep the expected failure or numerical reference separate from the code under test.
- Keep the portable asset contract independent of file formats, game engines and authoring dependencies. Check the [consumer boundary](docs/integration.md) after changing a loader or payload.
- Put operation semantics in the Forge facade so CLI and MCP clients see the same decisions. Demonstrate a failed publication that leaves the previous revision usable.
- For a contract change, include a migration example, an older-input test and a future-version rejection test. Regenerate intentional schema changes with `cargo xtask write-schemas`, inspect the diff and rerun `cargo xtask check-schemas`.
- Use original assets or document permission, source, attribution and hashes in the [fixture inventory](fixtures/manifest.json). Keep private models, credentials, personal paths and unrelated logs out of patches.

## Run the checks

The CPU suite has no display requirement. The external validator is a separate step.

```sh
cargo fmt --all -- --check
cargo check --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --no-default-features --locked
cargo xtask check-schemas
cargo xtask demo helmet --out target/demo/helmet
cargo xtask demo chest --out target/demo/chest
cargo xtask verify-assets
cargo xtask verify-consumer
```

For graphics work, build with `cargo build --locked -p ronin-cli --features gpu` and run `cargo test --locked -p ronin-preview-gpu --features gpu` on a machine with a compatible adapter. Include the actual backend and test result. Follow the [Unity instructions](docs/integration.md) for importer changes. Use `cargo xtask package-smoke` for packaging changes.

The helmet demo checks a strict edit and negative cases. The chest demo drives a local MCP process. The asset check validates positive examples and expects the deliberately broken example to fail. The consumer check builds the two independent dependency graphs and compares their results.

## Engine changes

From a full checkout, install the toolchain above, Python 3.11 or later and Node. Run the following commands. Use the [Engine guide](https://github.com/HayatoG/ronin-engine/tree/main/engine) for host-specific checks.

```sh
cd engine
npm ci --prefix tools/ts --ignore-scripts --no-audit
cargo fetch --locked
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo xtask verify-forge
cargo xtask verify-schemas
```

For a new asset, record the license that applies to it in its manifest. Do not apply the project's license to external work by default. Regenerate and inspect the affected inventories when updating a dependency. The [release checklist](docs/open-source.md) explains which files ship with each artifact.

## Prepare the review

Describe the observable change, list the checks you ran and call out any platform or adapter left unverified. Include the smallest reproduction and the previous and new results. Update [compatibility](docs/compatibility.md) and the [changelog](CHANGELOG.md) when behavior changes. Keep distribution archives and build output out of the patch. Binary and registry releases are separate from publishing the source.
