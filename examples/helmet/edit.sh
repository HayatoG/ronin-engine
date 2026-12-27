#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."

work=$(mktemp -d)
project="$work/hero.forge.json"
batch=examples/helmet/scale.json
echo "Working directory $work"
cargo xtask fixtures "$work/input"

run_forge_cli() {
  cargo run --quiet --locked -p ronin-cli -- "$@" --json
}
read_project_revision() {
  node -p 'JSON.parse(require("node:fs").readFileSync(process.argv[1], "utf8")).revision' "$project"
}

run_forge_cli import "$work/input/hero.glb" --out "$project"
run_forge_cli inspect "$project"
initial=$(read_project_revision)
run_forge_cli plan "$project" --batch "$batch"
test "$(read_project_revision)" = "$initial"
run_forge_cli apply "$project" --batch "$batch"
run_forge_cli inspect "$project"
run_forge_cli undo "$project" --expected-revision "$(read_project_revision)"
run_forge_cli inspect "$project"
run_forge_cli redo "$project" --expected-revision "$(read_project_revision)"
run_forge_cli inspect "$project"
