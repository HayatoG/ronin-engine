# Ronin geometry

All positions use metres with +Y up and counterclockwise front faces. Every corner owns a normal, UV and tangent with handedness. The default primitives use flat shading. The same position can have different attributes on neighboring faces.

`primitive` takes full dimensions and centers the sampled bounding box at the origin. The plane occupies XZ. Cylinder and sphere use the requested number of radial segments. `profile.extrude` fits one XZ ring to the X and Z dimensions, then extrudes along Y. Clockwise and counterclockwise input are supported. The ring can repeat its first vertex once to close it. Holes, multiple rings and self-intersections fail. The local profile supports 3 to 4,096 corners and generation checks the five-million-triangle limit before expanding a sphere.

`triangulate` returns face-local corner indices. It projects a planar polygon along the dominant normal axis, checks crossings, and clips ears without modifying the original mesh. The planarity tolerance is 0.00001 times the maximum distance from the first corner. Projection and topology checks use double precision.

Use `mesh.adjacency()` for edge incidences, neighboring faces, vertex fans and connected components. `mesh.diagnose()` reports the tested conditions and an explicit list of unchecked ones. `mesh.validate(true)` requires a consistently oriented closed manifold. With `false`, boundary edges are permitted. Neither variant tests intersections between distinct faces in 3D.

Run `cargo test --locked -p ronin-geometry` from the Forge workspace.
