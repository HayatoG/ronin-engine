#!/bin/sh
# From any directory, run the CPU portion without creating a device.
set -eu
cd "$(dirname "$0")/.."
cargo fetch --locked
export CARGO_NET_OFFLINE=true
cargo fmt --all -- --check
cargo check --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test --locked -p ronin-sim --no-default-features
cargo xtask verify-forge
cargo xtask verify-swap
cargo xtask test-headless
cargo xtask verify-schemas
cargo xtask test-spatial
cargo xtask test-qa
