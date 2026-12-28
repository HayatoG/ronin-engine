# Ronin Forge changelog

## Unreleased

- Adopted [MIT OR Apache-2.0](LICENSE-STATUS.md) for original Ronin Forge and Engine components. Newly assembled packages include both licenses. See the [release checklist](docs/open-source.md) for third-party checks.
- Added optional asset license declarations to `forge.create` and displayed the declared terms in `forge inspect`. New user assets default to local use pending a declaration.

## 1.0.0 · Local release

This is the first local Forge 1.0 package. It is unpublished and has no distribution signature or notarization. The [release record](docs/release.md) identifies the tested host and checks. Read the [license status](LICENSE-STATUS.md) before redistribution.

### Authoring

- Build parametric JSON recipes with named parts, materials, pivots, arrays, shared instances, modifiers and clips. The [chest](examples/chest/chest.forge.json) and [door](examples/door/door.forge.json) demonstrate animated hinges.
- Import GLB or a restricted [local glTF](docs/gltf-local.md) tree. Retain the GLB by content hash, inspect references and copy an unchanged source with `exact`.
- Plan and apply a revision-checked local scale edit to an eligible rigid leaf. Verify a `strict` export against the original, undo or redo an imported edit and recover the previous revision after an interrupted publication.
- Edit positions on a [reference character](docs/character.md) without changing topology. Export static OBJ geometry with an explicit loss report.

### Inspection and delivery

- Generate CPU previews, four-view sheets, object ID maps, depth and normals. A separate GPU feature enables offscreen rendering on a compatible adapter.
- Use a shared CLI and local MCP interface with [versioned reports](schemas/report.v1.json), structured diagnostics and bounded inspection pages.
- Bake rigid and deformable game assets with a versioned GLB and manifest pair, collision data, levels of detail and a coverage report. Compare the [four reference packages](examples/game/checksums.json) through separate runtime and authoring consumers.
- Exercise the Unity adapter in EditMode using the pinned editor and importer. The [compatibility matrix](docs/compatibility.md) describes the tested features and platform gaps.

### Migration and limits

A v0 import-only project migrates in memory and writes v1 on the next successful edit. Back up the entire project before upgrading. Future versions are refused. Unknown extensions can restrict a GLB to opaque copying. The [format matrix](docs/format-matrix.md) covers individual extension probes. Geometry booleans and barycentric transfer remain experimental.
