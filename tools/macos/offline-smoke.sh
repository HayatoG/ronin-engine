#!/usr/bin/env bash
# Run only on the local archive built by this checkout.
set -euo pipefail
project=$(cd "$(dirname "$0")/../.." && pwd -P)
archive=${1:?pass the tar.gz produced by cargo xtask package}
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cp "$archive" "$work/input.tar.gz"
cd "$work"
mkdir home temp
tar -xzf input.tar.gz
set -- ronin-forge-*-macos-aarch64
[[ $# -eq 1 && -x $1/bin/ronin-forge ]]
profile='(version 1)(allow default)(deny network*)(deny file-read* file-write* (subpath (param "ROOT")))'
/usr/bin/env -i PATH=/usr/bin:/bin HOME="$work/home" TMPDIR="$work/temp/" \
    /usr/bin/sandbox-exec -D "ROOT=$project" -p "$profile" /bin/bash -euo pipefail -c '
    if /bin/cat "$1/Cargo.toml" 2>/dev/null >/dev/null; then exit 8; fi
    printf "%s\n" "Repository read refused. Network denied by process profile."
    "$2/bin/ronin-forge" --version
    /bin/bash "$2/examples/exact/roundtrip.sh" >exact.log
    /bin/bash "$2/examples/helmet/edit.sh" >edit.log
    "$2/bin/ronin-forge" bake "$2/examples/chest/chest.forge.json" --profile game-static --out game --json
    "$2/bin/ronin-forge" preview game/model.glb --out views --size 256 --views iso --json
    test -s game/model.ronin.json && test -s views/iso.png
    printf "%s\n" "PASS exact, helmet transactions, chest bake and CPU preview"
' offline-test "$project" "$1"
