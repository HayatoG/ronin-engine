#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."

work=$(mktemp -d)
project="$work/hero.forge.json"
batch=examples/helmet/scale.json
echo "Working directory $work"
if [[ -x bin/ronin-forge ]]; then
  mkdir "$work/input"
  cp fixtures/generated/hero.glb "$work/input/hero.glb"
  run_forge_cli() { bin/ronin-forge "$@" --json; }
else
  cargo xtask fixtures "$work/input"
  run_forge_cli() { cargo run --quiet --locked -p ronin-cli -- "$@" --json; }
fi

read_project_revision() {
  local rev
  rev=$(sed -nE 's/^[[:space:]]*"revision":[[:space:]]*"(rev_[0-9a-f]{64})".*/\1/p' "$project")
  test -n "$rev" && printf '%s\n' "$rev"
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
