#!/bin/sh
# Opt-in hardware job. Run on an idle macOS host with AC power and a display.
set -eu
cd "$(dirname "$0")/.."
out=${1:?Supply a fresh path relative to engine/ for the new measurements}
mkdir -p "$(dirname "$out")"
mkdir "$out"
cargo build --release --locked -p ronin-cli
bin=${CARGO_TARGET_DIR:-target}/release/ronin
run_profile() {
    scenario=$1
    mode=$2
    suffix=$3
    shift 3
    file="$scenario-$suffix.json"
    if [ -n "${RONIN_COMPARE_DIR:-}" ]; then
        set -- "$@" --compare "$RONIN_COMPARE_DIR/$file"
    fi
    "$bin" --root examples/courtyard profile --scenario "$scenario" --mode "$mode" --json --out "$out/$file" "$@"
}
for scenario in complete_run empty chests_256 hot_swap; do
    run_profile "$scenario" headless headless
done
run_profile complete_run desktop desktop
run_profile complete_run desktop control --no-readback
for scenario in empty chests_256 hot_swap; do
    run_profile "$scenario" offscreen offscreen
done
RONIN_PROFILE_GPU=1 cargo run --release --locked -q -p xtask -- test-profile
cargo xtask test-jobs
