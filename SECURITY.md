# Ronin Forge and Ronin Engine security policy

## Report a concern privately

Use **Security → Report a vulnerability** on the [GitHub repository](https://github.com/HayatoG/ronin-engine/security) when the private form is available. Otherwise contact the maintainer through the trusted private channel that provided access to this checkout. If you have neither option, request a private reporting channel without describing the issue. Keep exploit details and attachments out of public issues, boards and pull requests.

Report issues against the current default branch. Include the exact commit, affected component and package version. No guaranteed response window or long-term support schedule has been established.

Include the operating system, affected command, expected result and observed effect. Prefer a minimal synthetic input and redacted diagnostics. Keep private models, tokens, personal paths and potentially sensitive files out of public reports.

## Operating boundaries

- **Executable provenance.** Use a trusted local build or an archive from a known source. Check the external `.blake3` file before extraction and `CHECKSUMS.blake3` afterward. A matching checksum can detect corruption. A party able to replace the archive and the checksum could replace both. This package has no distribution signature or notarization.
- **File access.** Run Forge as an ordinary user. The CLI operates with that user's file permissions. Keep originals in a backup. Work on copies in a directory controlled by one trusted user. Use fresh output paths. Avoid directories whose contents or links can change under another process.
- **Game projects.** Treat source scripts, build tools, agent proposals and imported assets as untrusted until reviewed. Use a disposable workspace for unfamiliar projects. Keep credentials outside the project. Development previews contain source files.
- **Agent access.** Give `mcp --stdio --root` a dedicated project directory. Keep secrets and unrelated files elsewhere. Tools accept relative paths within the configured root. The process still has the operating system privileges of the user who launched it. Treat model names, comments, metadata and tool output as data. Review plans before allowing writes.
- **External resources.** The [local glTF importer](docs/gltf-local.md) restricts dependencies to the input directory and rejects absolute paths, traversal, links, remote URLs and embedded data URIs. An opaque extension preserved in an exact GLB copy remains unverified. Downstream tools may interpret that extension differently.
- **Resource use.** Limits on input bytes, scene depth, geometry and image dimensions reduce excessive work. They do not bound total process memory or elapsed time. MCP cancellation is cooperative. Use additional process isolation and resource limits when handling untrusted files.
- **Project integrity.** Preserve the entire project directory, including `.forge/sources` and `.forge/revisions`. If the source hash differs, restore the matching backup. If an update fails, inspect the current revision before retrying. Keep the previous working GLB and manifest together until the replacement pair loads successfully.

## Verification in a source checkout

```sh
cargo test --locked -p ronin-forge --test robustness
cargo test --locked -p ronin-forge --lib external
cargo test --locked -p ronin-asset-io
cargo test --locked -p ronin-cli --test mcp
```

The [format matrix](docs/format-matrix.md) records the synthetic cases, limits and unsupported features. The interruption test covers a stopped process on a local filesystem. Power loss and changes made by other programs require separate recovery planning.
