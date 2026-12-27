# ForgeDocument v1

The facade computes the lowercase BLAKE3 digest from the original GLB and passes that digest and the validated JSON to `ForgeDocument::new`. Store the original bytes under the project-relative path returned in `source_path`. The map `ids` associates original JSON pointers with first-import identities. Primitive, morph target, animation sampler and channel numbers each follow their own original traversal order.

Read the manifest with `ForgeDocument::decode`. Open the immutable source within the project directory, parse it and call `validate_source` with its independently computed hash and JSON. This last step checks the source and every identity. Content digests detect accidental changes. They do not authenticate a document.

The synthetic v0 fixture contains `schema_version` equal to 0, `source_hash`, `source_path` and `ids`. Decoding upgrades that import in memory and initializes generation zero with empty operation history. A v0 document carrying edits fails explicitly. See `tests/document.rs` for a complete migration example.

For a new revision, validate and update a private copy, update history and invoke `advance_revision()` once. The revision includes the previous revision and incremented generation, so undoing a change does not revalidate stale plans. The caller owns concurrency, semantic validation of the operation batch and atomic file publication.
