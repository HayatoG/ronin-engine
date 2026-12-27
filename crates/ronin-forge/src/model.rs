//! Rebuild immutable resources by geometry inputs. Transform-only changes reuse
//! mesh data. Content keys exclude instance identity, paths and wall clocks.
use crate::{hash, read_limited, storage};
use anyhow::{Context, Result, ensure};
use ronin_asset::{AssetBundle, Material, Mesh, Node, Primitive};
use ronin_document::recipe::{Modifier, Selection};
pub use ronin_document::recipe::{Part, Recipe};
use ronin_geometry::{self as geometry, Mesh as Editable};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

const QUOTA: usize = 128 * 1024 * 1024;
const TRIS: usize = 5_000_000;

pub fn recipe(path: &Path) -> Result<Recipe> {
    let doc = ronin_gltf::parse_json(&read_limited(path)?)?;
    serde_json::from_value(doc).context("E_CONTRACT: invalid procedural recipe")
}

#[derive(Default)]
pub struct Builder {
    memory: BTreeMap<String, Arc<Editable>>,
    size: usize,
    packed: BTreeMap<String, Primitive>,
    pub packed_reused: usize,
    pub packed_rebuilt: usize,
    disk: Option<PathBuf>,
    pub hits: usize,
    pub misses: usize,
}

fn key(p: &Part, seed: u64, steps: &[Modifier]) -> Result<String> {
    Ok(hash(&serde_json::to_vec(&(
        "geometry-2",
        steps,
        &p.material,
        "m",
        seed,
        "default",
        &p.kind,
        p.size,
        p.segments,
        &p.profile,
        p.offset,
        p.mirror,
    ))?))
}

fn generate(p: &Part) -> Result<Editable> {
    crate::activity::add(|v| v.mesh_rebuilds += 1);
    ensure!(
        p.size.iter().all(|s| s.is_finite() && *s > 0.),
        "E_CONTRACT: non-positive size in {}",
        p.id
    );
    ensure!(
        p.profile.len() <= 4096 && p.segments <= 1024,
        "E_LIMIT: primitive subdivisions"
    );
    let mut mesh = geometry::primitive(&p.kind, p.size, p.segments, &p.profile)?;
    for pos in &mut mesh.positions {
        if p.mirror {
            pos[0] *= -1.;
        }
        for (x, d) in pos.iter_mut().zip(p.offset) {
            *x += d;
        }
    }
    if p.mirror {
        for f in &mut mesh.faces {
            f.corners.reverse();
            for c in &mut f.corners {
                c.normal[0] *= -1.;
                c.tangent[0] *= -1.;
                c.tangent[3] *= -1.;
            }
        }
    }
    for f in &mut mesh.faces {
        f.material = p.material.clone();
    }
    mesh.validate(p.kind != "plane")?;
    Ok(mesh)
}

fn load_cache(file: &Path, key: &str) -> Result<Editable> {
    let meta = std::fs::symlink_metadata(file)?;
    ensure!(
        meta.is_file() && meta.len() <= QUOTA as u64,
        "invalid cache file"
    );
    let input = read_limited(file)?;
    let (digest, payload) = input.split_at_checked(64).context("corrupt cache")?;
    let mut h = blake3::Hasher::new();
    h.update(key.as_bytes()).update(payload);
    ensure!(digest == h.finalize().to_hex().as_bytes(), "cache mismatch");
    let mesh: Editable = serde_json::from_slice(payload)?;
    mesh.validate(false)?;
    Ok(mesh)
}

fn store_cache(path: &Path, key: &str, mesh: &Editable) -> Result<()> {
    let payload = serde_json::to_vec(mesh)?;
    if payload.len() > QUOTA {
        return Ok(());
    }
    std::fs::create_dir_all(path)?;
    let used = std::fs::read_dir(path)?.try_fold(0usize, |n, e| -> Result<_> {
        Ok(n.saturating_add(e?.metadata()?.len() as usize))
    })?;
    if used.saturating_add(payload.len() + 64) > QUOTA {
        return Ok(());
    }
    let mut h = blake3::Hasher::new();
    h.update(key.as_bytes()).update(&payload);
    let mut bytes = h.finalize().to_hex().as_bytes().to_vec();
    bytes.extend(payload);
    let target = path.join(format!("{key}.mesh"));
    // A competing writer may have finished since the first read. Repair only
    // invalid regular entries generated in this content-addressed namespace.
    match std::fs::symlink_metadata(&target) {
        Ok(meta) if meta.is_file() && load_cache(&target, key).is_err() => {
            storage::publish(&target, &bytes, true)?
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            storage::publish(&target, &bytes, false)?
        }
        _ => {}
    }
    Ok(())
}

fn pack(mesh: &Editable, material: usize, name: &str) -> Result<Primitive> {
    let mut packed = Primitive {
        material: Some(material),
        ..Default::default()
    };
    let mut unique = BTreeMap::new();
    for f in mesh.faces.iter().filter(|f| f.material == name) {
        for tri in geometry::triangulate(f, mesh)? {
            for local in tri {
                let c = &f.corners[local];
                let identity = (
                    c.vertex,
                    c.normal.map(f32::to_bits),
                    c.uv.map(f32::to_bits),
                    c.tangent.map(f32::to_bits),
                );
                let index = unique.entry(identity).or_insert_with(|| {
                    let index = packed.positions.len() as u32;
                    packed.positions.push(mesh.positions[c.vertex]);
                    packed.normals.push(c.normal);
                    packed.uvs.push(c.uv);
                    packed.tangents.push(c.tangent);
                    index
                });
                packed.indices.push(*index);
            }
        }
    }
    Ok(packed)
}

impl Builder {
    pub fn cached(path: &Path) -> Self {
        Self {
            disk: Some(path.to_path_buf()),
            ..Default::default()
        }
    }
    fn resource(&mut self, p: &Part, key: &str, steps: &[Modifier]) -> Result<Arc<Editable>> {
        if let Some(found) = self.memory.get(key) {
            self.hits += 1;
            return Ok(found.clone());
        }
        let disk = self
            .disk
            .as_ref()
            .and_then(|dir| load_cache(&dir.join(format!("{key}.mesh")), key).ok());
        let mesh = if let Some(m) = disk {
            self.hits += 1;
            m
        } else {
            self.misses += 1;
            let (m, _) = crate::modifiers::apply(generate(p)?, steps)?;
            if let Some(dir) = &self.disk {
                let _ = store_cache(dir, key, &m);
            }
            m
        };
        let size = mesh.positions.len() * 12
            + mesh
                .faces
                .iter()
                .map(|f| 64 + f.corners.len() * std::mem::size_of::<geometry::Corner>())
                .sum::<usize>();
        if self.size + size > QUOTA {
            self.memory.clear();
            self.packed.clear();
            self.size = 0;
        }
        let mesh = Arc::new(mesh);
        if size <= QUOTA {
            self.size += size;
            self.memory.insert(key.to_string(), mesh.clone());
        }
        Ok(mesh)
    }

    pub fn build(&mut self, recipe: &Recipe) -> Result<AssetBundle> {
        let parts = recipe.evaluate()?;
        ensure!(parts.len() <= 100000, "E_LIMIT: too many parts");
        let index: BTreeMap<_, _> = parts
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id.as_str(), i))
            .collect();
        ensure!(index.len() == parts.len(), "E_CONTRACT: duplicate part id");
        ensure!(
            recipe.modifiers.keys().all(|k| index
                .get(k.as_str())
                .is_some_and(|&i| parts[i].kind != "group")),
            "E_SELECTION: unknown modifier target"
        );
        let mut bundle = AssetBundle {
            version: 1,
            revision: recipe.revision()?,
            ..Default::default()
        };
        let mut materials = BTreeMap::<String, usize>::new();
        let mut resources = BTreeMap::new();
        let mut triangles = 0usize;
        self.hits = 0;
        self.misses = 0;
        self.packed_reused = 0;
        self.packed_rebuilt = 0;
        for part in &parts {
            crate::check_cancel()?;
            let parent = part
                .parent
                .as_deref()
                .map(|id| index.get(id).copied().context("E_REFERENCE: missing group"))
                .transpose()?;
            let mut node = Node {
                id: part.id.clone(),
                parent,
                translation: part.pivot,
                rotation: part.rotation,
                scale: [1.; 3],
                ..Default::default()
            };
            if part.kind != "group" {
                let mat = *materials.entry(part.material.clone()).or_insert_with(|| {
                    let i = bundle.materials.len();
                    let metal = part.material.contains("metal")
                        || part.material.contains("iron")
                        || part.material.contains("brass");
                    bundle.materials.push(Material {
                        id: part.material.clone(),
                        base_color: part.color,
                        metallic: if metal { 0.9 } else { 0. },
                        roughness: if metal { 0.35 } else { 0.72 },
                        ..Default::default()
                    });
                    i
                });
                ensure!(
                    bundle.materials[mat].base_color == part.color,
                    "E_CONTRACT: inconsistent material {}",
                    part.material
                );
                let steps = recipe
                    .modifiers
                    .get(&part.id)
                    .map_or(&[][..], Vec::as_slice);
                let id = key(part, recipe.seed, steps)?;
                let mesh = self.resource(part, &id, steps)?;
                let resource = (id.clone(), mat);
                let slot = if let Some(&i) = resources.get(&resource) {
                    i
                } else {
                    let mut primitives = vec![];
                    for name in mesh
                        .faces
                        .iter()
                        .map(|f| &f.material)
                        .collect::<std::collections::BTreeSet<_>>()
                    {
                        let mat = if name == &part.material {
                            mat
                        } else {
                            let color = *recipe
                                .materials
                                .get(name)
                                .context("E_MATERIAL: unknown face material")?;
                            *materials.entry(name.clone()).or_insert_with(|| {
                                let index = bundle.materials.len();
                                bundle.materials.push(Material {
                                    id: name.clone(),
                                    base_color: color,
                                    metallic: 0.,
                                    roughness: 0.72,
                                    ..Default::default()
                                });
                                index
                            })
                        };
                        let group = format!("{id}/{name}");
                        let packed = if let Some(saved) = self.packed.get(&group) {
                            let mut cached = saved.clone();
                            cached.material = Some(mat);
                            self.packed_reused += 1;
                            cached
                        } else {
                            let packed = pack(&mesh, mat, name)?;
                            let bytes = packed.positions.len() * 48 + packed.indices.len() * 4;
                            if bytes + self.size <= QUOTA {
                                self.packed.insert(group, packed.clone());
                                self.size += bytes;
                            }
                            self.packed_rebuilt += 1;
                            packed
                        };
                        primitives.push(packed);
                    }
                    let i = bundle.meshes.len();
                    bundle.meshes.push(Mesh {
                        id: format!("mesh_{id}_{mat}"),
                        primitives,
                    });
                    resources.insert(resource, i);
                    i
                };
                triangles = triangles
                    .checked_add(
                        bundle.meshes[slot]
                            .primitives
                            .iter()
                            .map(|p| p.indices.len() / 3)
                            .sum(),
                    )
                    .context("E_LIMIT: triangle overflow")?;
                ensure!(triangles <= TRIS, "E_LIMIT: triangle budget exceeded");
                node.mesh = Some(slot);
            }
            bundle.nodes.push(node);
        }
        for (id, surface) in &recipe.surfaces {
            let m = materials.get(id).context("E_MATERIAL: unused surface")?;
            bundle.materials[*m].surface = surface.clone();
        }
        crate::animation::apply_clips(&mut bundle, recipe)?;
        bundle.validate()?;
        Ok(bundle)
    }
}

pub fn inspect_recipe(recipe: &Recipe) -> Result<Value> {
    let bundle = Builder::default().build(recipe)?;
    let bounds = bundle.node_bounds()?;
    let nodes: Vec<_> = bundle
        .nodes
        .iter()
        .enumerate()
        .map(|(index, n)| {
            json!({"index":index,"id":n.id,"name":n.id,"parent":n.parent,
        "mesh":n.mesh,"pivot":n.translation,"rotation":n.rotation,
        "eligible":n.mesh.is_some(),"aabb_global":bounds[index],"space":"world","pose":"rest"})
        })
        .collect();
    let triangles: usize = bundle
        .meshes
        .iter()
        .flat_map(|m| &m.primitives)
        .map(|p| p.indices.len() / 3)
        .sum();
    Ok(
        json!({"revision":bundle.revision,"nodes":nodes,"parameters":recipe.parameters,
        "materials":bundle.materials,"triangles":triangles,"clips":bundle.clips.iter().map(|c|json!({"id":c.id,"duration":c.duration(),"tracks":c.tracks.len()})).collect::<Vec<_>>()}),
    )
}

pub fn build(input: &Path, out: &Path) -> Result<Value> {
    let recipe = recipe(input)?;
    let mut builder = Builder::cached(
        &out.parent()
            .context("E_IO: output parent")?
            .join(".forge/cache"),
    );
    let bundle = builder.build(&recipe)?;
    let bytes = ronin_gltf::encode(&bundle)?;
    let asset = crate::SourceAsset::parse(bytes)?;
    storage::publish(out, asset.bytes(), false)?;
    Ok(
        json!({"revision":bundle.revision,"hash":asset.hash(),"artifacts":[out],
        "parts":bundle.nodes.len(),"meshes":bundle.meshes.len(),
        "metrics":{"geometry_hits":builder.hits,"geometry_misses":builder.misses,"bytes":asset.bytes().len()}}),
    )
}

pub fn select(recipe: &Recipe, part: &str, selection: &Selection) -> Result<Value> {
    let parts = recipe.evaluate()?;
    let p = parts
        .iter()
        .find(|p| p.id == part)
        .context("E_SELECTION: unknown part")?;
    let steps = recipe.modifiers.get(part).map_or(&[][..], Vec::as_slice);
    let (mesh, map) = crate::modifiers::apply(generate(p)?, steps)?;
    let mut result = crate::modifiers::measure(&mesh, selection)?;
    result["revision"] = json!(recipe.revision()?);
    result["face_map"] = json!(map.iter().take(64).collect::<Vec<_>>());
    Ok(result)
}
