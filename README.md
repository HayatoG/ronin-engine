# ![Ronin Engine and Ronin Forge](docs/images/ronin-engine-forge.webp)

<p align="center">
  <a href="https://github.com/HayatoG/ronin-engine/blob/main/engine/README.md">Engine guide</a> ·
  <a href="#build-a-chest-and-inspect-its-animation">Forge walkthrough</a> ·
  <a href="docs/ronin-2/README.md">Roadmap</a> ·
  <a href="CONTRIBUTING.md">Contribute</a> ·
  <a href="https://github.com/sponsors/HayatoG">♥ Sponsor</a>
</p>

**Ronin Engine** runs 3D games in a standalone Rust player. Write gameplay with the TypeScript SDK and use **Ronin Forge** to build, animate and verify the models in your scenes. Both tools support the command line and MCP.

| Santuário do Ronin | A Vigília das Lanternas |
|:---:|:---:|
| ![Ronin at the temple gate with Iniciar jornada selected in the main menu](docs/images/courtyard-menu.webp) | ![The player approaching the second lantern with the objective, inventory and interaction prompt visible](docs/images/lanterns-hud.webp) |
| Unlock the gate and bring the seal to the altar. | Collect three lanterns in the garden at dusk. |

The [player gallery](https://github.com/HayatoG/ronin-engine/blob/main/engine/README.md#interface-do-player) shows six screenshots from the two playable examples. The [Ronin Studio](docs/ronin-2/S00.md) visual editor is planned for 2.0.

The root Cargo workspace [builds Forge](#build-from-a-source-checkout). The [Engine workspace](https://github.com/HayatoG/ronin-engine/tree/main/engine) lives in `engine/`. See the [security policy](SECURITY.md) to report a vulnerability.

Original Ronin components are licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. You may create commercial games with proprietary code. Check [scope and third-party terms](LICENSE-STATUS.md) and the [release checklist](docs/open-source.md) before distributing a build.

## Ronin Forge 1.0.0

**Local build for macOS on Apple silicon.** [Guia em português](docs/guia.md) · [Compatibility](docs/compatibility.md) · [Changelog](CHANGELOG.md)

Ronin Forge builds and edits 3D game assets from the command line. Start from a JSON recipe to make a hinged chest or a doorway. Import a GLB to resize one rigid attachment while preserving the original source. Bake the result into a GLB, a versioned game manifest and a report. CPU previews and the local MCP server work without a display or an online account.

The local Forge 1.0.0 binary has no distribution signature or notarization. Check the [release record](docs/release.md), [license terms](LICENSE-STATUS.md) and [third-party notices](THIRD_PARTY_NOTICES.txt) before sharing it.

## Install the local package

Start in the folder containing the archive and its matching checksum. Use a trusted copy of `b3sum` for verification. The examples use `b3sum` 1.8.9. It is an external checksum utility. Forge itself runs without it. Run each step only if the preceding one succeeds.

```sh
release=ronin-forge-1.0.0-macos-aarch64
b3sum --check "$release.tar.gz.blake3"
mkdir -p "$HOME/.local/opt"
test ! -e "$HOME/.local/opt/$release" && tar -xzf "$release.tar.gz" -C "$HOME/.local/opt"
cd "$HOME/.local/opt/$release"
b3sum --check CHECKSUMS.blake3
./bin/ronin-forge --version
./bin/ronin-forge capabilities --json
```

The versioned directory is the installation. Keep your assets elsewhere. If the target directory already exists, use a fresh installation directory. The package includes the executable, example inputs, schemas and documentation. The Rust workspace, independent consumer, Unity project and external model validator are separate development tools.

## Build a chest and inspect its animation

The [chest recipe](examples/chest/chest.forge.json) defines a hinged lid. These Forge previews show it opening over one second.

| 0 s · Closed | 0.5 s · Halfway | 1 s · Open |
|:---:|:---:|:---:|
| ![Wooden chest with the lid shut](docs/images/chest-0.webp) | ![Lid rotating around the rear hinge](docs/images/chest-0.5.webp) | ![Lid open to 100 degrees](docs/images/chest-1.webp) |

Run from the installed directory in a POSIX shell. Each run uses a new output directory. Leave this shell open for the next example.

```sh
forge="$PWD/bin/ronin-forge"
work=$(mktemp -d)
echo "$work"
"$forge" build examples/chest/chest.forge.json --out "$work/chest.glb" --json
"$forge" preview "$work/chest.glb" --backend cpu --time 0.5 --size 256 --out "$work/views" --json
"$forge" bake examples/door/door.forge.json --profile game-static --out "$work/door" --json
```

Open `views/sheet.png` under the printed directory to see four views halfway through the opening clip. The `door` directory contains `model.glb`, `model.ronin.json` and `report.json`. Keep the GLB and manifest together. The runtime checks their integrity before loading them.

## Resize only the helmet

The supplied [batch](examples/helmet/scale.json) targets the initial revision of the bundled hero. It changes the local scale of `Helmet` by 15%. The other instance, `Spare`, shares its mesh and must stay unchanged.

```sh
hero=fixtures/generated/hero.glb
project="$work/hero.forge.json"
batch=examples/helmet/scale.json
"$forge" import "$hero" --out "$project" --json
"$forge" export "$project" --policy exact --out "$work/copy.glb" --json
cmp "$hero" "$work/copy.glb"
"$forge" inspect "$project" --eligible-only --json
"$forge" plan "$project" --batch "$batch" --json
"$forge" apply "$project" --batch "$batch" --json
"$forge" export "$project" --policy strict --out "$work/edited.glb" --json
"$forge" verify "$hero" "$work/edited.glb" --batch "$batch" --json
```

Check `ok`, `changed` and `unverified` in each response. For your own model, use its node ID and current revision. Review the plan before applying it. Keep the hidden `.forge` directory beside the project file when moving or backing it up. [Preservation rules](docs/preservation.md) explain which changes can be verified.

## Use Forge from an agent

Configure your MCP client to launch `bin/ronin-forge mcp --stdio --root /absolute/project` with absolute paths. Create a dedicated project directory first. The [client configuration](examples/mcp/codex.toml) and [agent guide](docs/agents.md) cover discovery, pagination, revision checks and a complete recipe edit. Read the [security guidance](SECURITY.md) before allowing writes.

## Update or remove

Install a new version alongside the existing one, test a copy of the project, then update the executable path in your shell and MCP client. To roll back, select the previous binary and the matching project backup. To uninstall, stop clients, remove their Forge configuration and delete only the versioned installation folder. Projects and generated outputs remain where you created them.

## Build from a source checkout

Use the pinned Rust toolchain and lockfile. The first build can require network access to populate the dependency cache.

```sh
cargo build --locked --release -p ronin-cli
cargo xtask package --out dist
cargo xtask package-smoke
```

The archive and its BLAKE3 checksum go under `dist`. The smoke test uses a separate temporary installation. Commands beginning with `cargo` in the documentation require a checkout. See [Contributing](CONTRIBUTING.md) for the test matrix, [format support](docs/format-matrix.md) for interchange limits and [the engine handoff](docs/engine-handoff.md) for the runtime API.
