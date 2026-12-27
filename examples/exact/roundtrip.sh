#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."

work=$(mktemp -d)
echo "Working directory $work"
if [[ -x bin/ronin-forge ]]; then
  mkdir "$work/input"
  cp fixtures/generated/hero.glb "$work/input/hero.glb"
  run_forge_cli() { bin/ronin-forge "$@" --json; }
else
  cargo xtask fixtures "$work/input"
  run_forge_cli() { cargo run --quiet --locked -p ronin-cli -- "$@" --json; }
fi
mkdir "$work/original"
run_forge_cli import "$work/input/hero.glb" \
  --out "$work/original/hero.forge.json"
mv "$work/original" "$work/Baú e espada"
mv "$work/input/hero.glb" "$work/reference.glb"
run_forge_cli export "$work/Baú e espada/hero.forge.json" \
  --policy exact --out "$work/copy.glb"
cmp "$work/reference.glb" "$work/copy.glb"
echo "Exact copy verified in $work"
