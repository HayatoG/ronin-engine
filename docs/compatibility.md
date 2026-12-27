# Ronin Forge 1.0.0 compatibility

This document covers the local Forge release. Keep executable versions, document schema versions and runtime contract versions separate. Use `ronin-forge --version` to identify the executable and `ronin-forge capabilities --json` to discover features on the current host.

## Platforms and integrations

| Environment | Evidence and scope |
| --- | --- |
| macOS on Apple silicon | Local development and CPU tests ran on an Apple M4. Use the `macos-aarch64` archive. See the [release record](release.md) for the packaged test. |
| macOS graphics | The optional GPU build ran on Metal. The default build supports CPU preview. Check `gpu_compiled` before requesting `--backend wgpu`. |
| Linux and Windows | CI definitions include CPU checks and independent Rust consumers. Native execution and installation remain unverified for this local release. |
| Rust | The source checkout pins Rust 1.98.1. Both the runtime and authoring modes of the separate consumer passed on four reference packages. |
| Unity | Editor 6000.7.1f1 and glTFast 6.21.0 passed six EditMode cases without graphics and six with Metal on the reference host. This was a separate project with a version-specific tangent correction, box colliders and protected LODs. Reduced replacement meshes in Unity remain unverified. |
| MCP | Local standard input and output. The tests use `2025-11-25`. The server also recognizes `2025-06-18`, `2025-03-26` and `2024-11-05` during initialization. Use the [agent guide](agents.md) for initialization, cancellation and paginated inspection. |

The archive includes the binary, examples, fixtures for the walkthrough, schemas and documentation. Cargo commands, repository evidence paths, the standalone Rust consumer and the Unity project require the source checkout. See [integration](integration.md) and [coordinate tests](coordinates.md) for the scope of the comparisons.

## Contract versions

| Contract | Accepted input and behavior |
| --- | --- |
| [Imported project](../schemas/forge.v1.json) | Schema 1 and import version 1. A v0 import containing only `schema_version`, `source_hash`, `source_path` and `ids` migrates in memory. Future versions fail with `E_VERSION`. |
| [Procedural recipe](../schemas/recipe.v1.json) | Schema 1. Recipes and imported projects both use `.forge.json`. Use `create` for recipes and `import` for interchange assets. |
| [Imported edit](../schemas/edit.v1.json) and [recipe edit](../schemas/recipe-edit.v1.json) | Schema 1, policy `strict` and the current `expected_revision`. Imported edits use `node.scale_local`. Recipe edits set parameters, materials and clips or append modifiers. |
| [Regional edit](../schemas/region.v1.json) | The request targets the expected GLB hash and a specific position accessor. Topology stays fixed within the [character profile](character.md). |
| [Bake profile](../schemas/bake.v1.json) | `game-static` permits rigid animation. `game-character` admits skins and morphs. A custom settings file must supply the complete profile. |
| [Distribution manifest](../schemas/manifest.v1.json) | Contract version 1. `model.glb` and `model.ronin.json` must refer to the same revision, content and resource tables. `report.json` records bake diagnostics. |
| [CLI and tool report](../schemas/report.v1.json) | Schema 1 includes `ok`. Read operation-specific details when present and tolerate additional report fields. Treat revision and resource IDs as opaque strings. |

Rust consumers exchange typed data through the versioned contract. Rebuild the consumer against the chosen crates and lockfile when upgrading. Use checked GLB and manifest pairs to exchange data across processes. The [engine handoff](engine-handoff.md) lists the relevant crate boundaries and regression checks.

## Upgrade an existing project

1. Close editing clients and back up the whole project, including the hidden `.forge` directory. Preserve original glTF files and all local dependencies separately.
2. Open the copy with `inspect`. A compatible v0 import loads as an initial v1 revision in memory. Inspection and planning leave the old file intact. For an unchanged import, export an `exact` copy and compare the bytes against the stored GLB.
3. Prepare a new edit from the reported revision. Check `plan` before `apply`. The first successful publication writes schema 1. Retry a revision conflict only after reading the current project and reconciling the intended edit.
4. Reopen the project and verify the exported result. For rollback, restore the previous project folder and executable together. Editing the schema number by hand can invalidate revisions or silently misrepresent old data.

The source test `cargo test --locked -p ronin-forge --test robustness old_project_migrates` covers the migration, a v1 edit and rejection of a future schema. The [integration tests](integration.md) exercise loading a mismatched pair while keeping the earlier revision active.

## Data limits

- **Source profile.** GLB 2.0, triangles and embedded PNG/JPEG. Limits include 256 MiB per file, 100,000 nodes, 256 hierarchy levels, five million triangles and 8,192 pixels per image side. A decoder can enforce a smaller aggregate budget. The independent runtime accepts one scene with named resources and TRS nodes.
- **External glTF.** The [local importer](gltf-local.md) uses a restricted directory on macOS or Linux with the required file APIs. Windows returns `E_EXTERNAL_UNSUPPORTED` for this route. `exact` applies to the assembled GLB. The original directory layout remains with the input files.
- **Interchange.** Opaque extension preservation is limited to structurally readable GLBs. Strict edits are blocked in those cases. Static OBJ export flattens transforms and reports losses. FBX and OBJ import are unavailable. See the [format matrix](format-matrix.md).
- **Edits and inspection.** A batch has 1–256 operations. Imported projects retain up to 32 undo entries. Inspection returns 64 nodes by default and accepts a limit up to 256. Follow `page.next` for later pages.
- **Agent protocol.** Requests are capped at 1 MiB and replies at 64 KiB. The 60-second tool deadline is cooperative. A client should inspect the current revision after interruption.
- **Preview.** One to four distinct views, 32–2,048 pixels per side. Transparency is approximate. Normal and occlusion maps are preserved for export but remain outside the preview's shading checks. See [preview](preview.md).
- **Experimental work.** The [box booleans](booleanas.md) and [barycentric transfer](character.md) are limited prototypes. Automatic simplification can retain the original mesh to protect its structure. [LOD error estimates](lod.md) and sampled pose comparisons describe the tested samples.

## CLI result codes

| Exit | Meaning |
| --- | --- |
| 0 | Operation completed. Review `losses` and `unverified`. |
| 2 | Invalid command line or request contract. |
| 3 | Rejected data, unsupported operation, invalid selection or another domain error. |
| 4 | Validation or preservation check failed. |
| 5 | Revision conflict or existing destination. |
| 6 | I/O, permissions, limits or cancellation. |
| 7 | Internal error. |

For MCP, inspect `result.isError` and `result.structuredContent.ok` on tool responses. JSON-RPC protocol errors are reported separately.
