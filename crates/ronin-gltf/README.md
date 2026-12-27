# Ronin GLB

`parse` retains source JSON members and the padded BIN for GLB 2.0. Keep
the original bytes for exact copying and use `split` to detect extra chunks.
Before interpreting the document, call `validate(&doc, &bin)`.
`accessor(&doc, &bin, index)?.rows()` yields little-endian, unscaled
elements without interleaving bytes. Check `component_type`, `components`
and `normalized` when decoding.

The initial local profile accepts triangle lists with or without indices,
scalar and vector accessors, floating-point MAT4, multiple primitives and
embedded PNG or JPEG. Validation checks core references, hierarchy, local
transforms, byte ranges, finite binary floats, triangle counts, joint lists,
animation target shapes and image dimensions. Decoded pixels, extension
semantics, full skinning and animation evaluation require separate checks.
The independent Khronos validator remains part of the export checks.

Optional unknown extensions stay opaque. Required extensions, external URIs,
sparse or implicit-zero accessors, compressed-only geometry and other image
formats cannot be interpreted in this profile. Do not authorize strict edits
based on structural validity alone.

Limits include 256 MiB per file, 512 MiB of aggregate accessor reads, 8192
pixels per side and 512 MiB of decoded image storage, 100000 nodes,
256 hierarchy levels and 5 million triangles. Header inspection does not
decompress pixel buffers.
