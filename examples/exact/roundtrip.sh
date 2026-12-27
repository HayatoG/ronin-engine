#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."

work=$(mktemp -d)
echo "Working directory $work"
cargo xtask fixtures "$work/input"
mkdir "$work/original"
cargo run --quiet --locked -p ronin-cli -- import "$work/input/hero.glb" \
  --out "$work/original/hero.forge.json" --json
mv "$work/original" "$work/Baú e espada"
mv "$work/input/hero.glb" "$work/reference.glb"
cargo run --quiet --locked -p ronin-cli -- export "$work/Baú e espada/hero.forge.json" \
  --policy exact --out "$work/copy.glb" --json
cmp "$work/reference.glb" "$work/copy.glb"
echo "Exact copy verified in $work"
