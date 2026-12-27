//! Closed glTF runtime profile, independent of the editable document and writer.
//! No filesystem, GPU, network or implicit external resource resolution.
use anyhow::{Context, Result, bail, ensure};
use ronin_asset::{
    AssetBundle, Clip, Influences, Interpolation, Material, Mesh, Morph, Node, Primitive, Skin,
    Track, TrackValues,
    pbr::{AlphaMode, Filter, Image, Sampler, Surface, TextureSlot, Wrap},
};
use serde::{
    Deserialize, Deserializer,
    de::{Error, MapAccess, Visitor},
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_BYTES: usize = 256 * 1024 * 1024;

// Typed records reject duplicate fields and unsupported extensions, external
// URIs, sparse accessors, cameras, matrix nodes and unknown semantics.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Document {
    asset: Asset,
    extras: Option<Metadata>,
    scene: usize,
    scenes: Vec<Scene>,
    #[serde(default)]
    nodes: Vec<BundleNode>,
    #[serde(default)]
    meshes: Vec<BundleMesh>,
    #[serde(default)]
    materials: Vec<BundleMaterial>,
    #[serde(default)]
    images: Vec<Embedded>,
    #[serde(default)]
    textures: Vec<Texture>,
    #[serde(default)]
    samplers: Vec<Sampling>,
    #[serde(default)]
    skins: Vec<Rig>,
    #[serde(default)]
    animations: Vec<Animation>,
    #[serde(default)]
    accessors: Vec<Accessor>,
    #[serde(default)]
    buffer_views: Vec<View>,
    #[serde(default)]
    buffers: Vec<Buffer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Asset {
    version: String,
    min_version: Option<String>,
    #[serde(rename = "generator")]
    _generator: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Metadata {
    ronin: Revision,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Revision {
    version: u32,
    revision: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Scene {
    #[serde(default)]
    nodes: Vec<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BundleNode {
    name: String,
    mesh: Option<usize>,
    skin: Option<usize>,
    weights: Option<Vec<f32>>,
    translation: Option<[f32; 3]>,
    rotation: Option<[f32; 4]>,
    scale: Option<[f32; 3]>,
    #[serde(default)]
    children: Vec<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BundleMesh {
    name: String,
    primitives: Vec<Shape>,
    weights: Option<Vec<f32>>,
    extras: Option<MorphNames>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MorphNames {
    target_names: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Shape {
    attributes: Attributes,
    indices: Option<usize>,
    material: Option<usize>,
    mode: Option<u32>,
    #[serde(default)]
    targets: Vec<Attributes>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BundleMaterial {
    name: String,
    pbr_metallic_roughness: Option<Factors>,
    alpha_mode: Option<String>,
    alpha_cutoff: Option<f32>,
    emissive_factor: Option<[f32; 3]>,
    #[serde(default)]
    double_sided: bool,
    normal_texture: Option<Slot>,
    occlusion_texture: Option<Slot>,
    emissive_texture: Option<Slot>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Factors {
    base_color_factor: Option<[f32; 4]>,
    metallic_factor: Option<f32>,
    roughness_factor: Option<f32>,
    base_color_texture: Option<Slot>,
    metallic_roughness_texture: Option<Slot>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Slot {
    index: usize,
    #[serde(default)]
    tex_coord: u32,
    scale: Option<f32>,
    strength: Option<f32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Embedded {
    buffer_view: usize,
    mime_type: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Texture {
    source: usize,
    sampler: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Sampling {
    wrap_s: Option<u32>,
    wrap_t: Option<u32>,
    mag_filter: Option<u32>,
    min_filter: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Rig {
    name: String,
    joints: Vec<usize>,
    skeleton: Option<usize>,
    inverse_bind_matrices: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Animation {
    name: String,
    channels: Vec<Channel>,
    samplers: Vec<Curve>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Channel {
    sampler: usize,
    target: Target,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Target {
    node: usize,
    path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Curve {
    input: usize,
    output: usize,
    interpolation: Option<Interpolation>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Buffer {
    byte_length: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct View {
    buffer: usize,
    #[serde(default)]
    byte_offset: usize,
    byte_length: usize,
    byte_stride: Option<usize>,
    target: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Accessor {
    buffer_view: usize,
    #[serde(default)]
    byte_offset: usize,
    component_type: u32,
    count: usize,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    normalized: bool,
    min: Option<Vec<f32>>,
    max: Option<Vec<f32>>,
}

struct Attributes(BTreeMap<String, usize>);
impl<'de> Deserialize<'de> for Attributes {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> std::result::Result<Self, D::Error> {
        struct Unique;
        impl<'de> Visitor<'de> for Unique {
            type Value = Attributes;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("attribute indices")
            }
            fn visit_map<M: MapAccess<'de>>(
                self,
                mut map: M,
            ) -> std::result::Result<Self::Value, M::Error> {
                let mut values = BTreeMap::new();
                while let Some((name, id)) = map.next_entry::<String, usize>()? {
                    if values.len() >= 128 || values.insert(name, id).is_some() {
                        return Err(M::Error::custom("too many or duplicate attributes"));
                    }
                }
                Ok(Attributes(values))
            }
        }
        decoder.deserialize_map(Unique)
    }
}

fn get<T>(items: &[T], i: usize) -> Result<&T> {
    items
        .get(i)
        .with_context(|| format!("E_REFERENCE: index {i} outside {} entries", items.len()))
}
fn debit(left: &mut usize, n: usize) -> Result<()> {
    *left = left
        .checked_sub(n)
        .context("E_LIMIT: runtime expansion budget")?;
    Ok(())
}

struct Stream<'a> {
    a: &'a Accessor,
    view: &'a View,
    bytes: &'a [u8],
    stride: usize,
    width: usize,
    components: usize,
}
impl<'a> Stream<'a> {
    fn new(doc: &'a Document, bin: &'a [u8], a: &'a Accessor) -> Result<Self> {
        let v = get(&doc.buffer_views, a.buffer_view)?;
        let components = match a.kind.as_str() {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            _ => bail!("E_FORMAT: unsupported accessor type"),
        };
        let width = match a.component_type {
            5121 => 1,
            5123 => 2,
            5125 | 5126 => 4,
            _ => bail!("E_FORMAT: unsupported component"),
        };
        ensure!(
            a.min
                .iter()
                .chain(a.max.iter())
                .all(|b| b.len() == components && b.iter().all(|x| x.is_finite()))
                && !(a.normalized && matches!(a.component_type, 5125 | 5126)),
            "E_FORMAT: invalid accessor metadata"
        );
        let element = width * components;
        let stride = v.byte_stride.unwrap_or(element);
        ensure!(
            stride >= element
                && a.byte_offset.is_multiple_of(width)
                && v.byte_offset.is_multiple_of(width)
                && (1..=15_000_000).contains(&a.count),
            "E_RANGE: invalid alignment, count or stride"
        );
        let span = (a.count - 1)
            .checked_mul(stride)
            .and_then(|n| n.checked_add(element))
            .context("E_RANGE: overflow")?;
        let bytes = v
            .slice(bin)?
            .get(a.byte_offset..)
            .and_then(|v| v.get(..span))
            .context("E_RANGE: accessor outside buffer view")?;
        Ok(Self {
            a,
            view: v,
            bytes,
            stride,
            width,
            components,
        })
    }
    fn word(&self, row: &[u8], component: usize) -> u32 {
        let offset = self.width * component;
        let mut data = [0; 4];
        data[..self.width].copy_from_slice(&row[offset..offset + self.width]);
        u32::from_le_bytes(data)
    }
}

impl View {
    fn slice<'a>(&self, bin: &'a [u8]) -> Result<&'a [u8]> {
        ensure!(
            self.buffer == 0
                && self.byte_length > 0
                && self
                    .byte_stride
                    .is_none_or(|s| (4..=252).contains(&s) && s.is_multiple_of(4))
                && self.target.is_none_or(|t| matches!(t, 34962 | 34963)),
            "E_RANGE: invalid buffer view"
        );
        bin.get(self.byte_offset..)
            .and_then(|b| b.get(..self.byte_length))
            .context("E_RANGE: buffer view outside GLB")
    }
}

struct Reader<'a> {
    streams: Vec<Stream<'a>>,
    left: usize,
}
impl Reader<'_> {
    // glTF permits interleaving for vertex attributes only.
    fn check_view(&self, id: usize, usage: Option<u32>) -> Result<()> {
        let s = get(&self.streams, id)?;
        ensure!(
            s.view.target.is_none() || s.view.target == usage,
            "E_FORMAT: incompatible buffer view target"
        );
        if usage == Some(34962) {
            ensure!(
                s.a.byte_offset.is_multiple_of(4) && s.stride.is_multiple_of(4),
                "E_FORMAT: vertex alignment"
            );
        } else {
            ensure!(
                s.view.byte_stride.is_none(),
                "E_FORMAT: unexpected non-vertex stride"
            );
        }
        Ok(())
    }
    fn rows<const N: usize>(&mut self, id: usize) -> Result<&Stream<'_>> {
        let s = get(&self.streams, id)?;
        ensure!(
            s.components == N,
            "E_FORMAT: accessor {id} expected {N} components"
        );
        debit(
            &mut self.left,
            s.a.count
                .checked_mul(N * 4)
                .context("E_LIMIT: accessor bytes")?,
        )?;
        Ok(s)
    }
    fn floats<const N: usize>(
        &mut self,
        id: usize,
        normalized: bool,
        bounds: bool,
    ) -> Result<Vec<[f32; N]>> {
        let s = self.rows::<N>(id)?;
        let factor = match (s.a.component_type, s.a.normalized) {
            (5126, false) => None,
            (5121, true) if normalized => Some(255.),
            (5123, true) if normalized => Some(65535.),
            _ => bail!("E_FORMAT: accessor {id} expected floats or supported normalized values"),
        };
        let mut lo = [f32::INFINITY; N];
        let mut hi = [f32::NEG_INFINITY; N];
        let mut data = Vec::with_capacity(s.a.count);
        for row in s.bytes.chunks(s.stride) {
            let mut p = [0.; N];
            for k in 0..N {
                let v = s.word(row, k);
                let x = factor.map_or_else(|| f32::from_bits(v), |scale| v as f32 / scale);
                ensure!(x.is_finite(), "E_NONFINITE: accessor {id}");
                lo[k] = lo[k].min(x);
                hi[k] = hi[k].max(x);
                p[k] = x;
            }
            data.push(p);
        }
        if bounds {
            ensure!(
                s.a.min.as_deref() == Some(&lo[..]) && s.a.max.as_deref() == Some(&hi[..]),
                "E_BOUNDS: accessor {id} metadata mismatch"
            );
        }
        Ok(data)
    }
    fn unsigned<const N: usize>(&mut self, id: usize) -> Result<Vec<[u32; N]>> {
        let s = self.rows::<N>(id)?;
        ensure!(
            !s.a.normalized
                && (matches!(s.a.component_type, 5121 | 5123)
                    || (N == 1 && s.a.component_type == 5125)),
            "E_FORMAT: invalid joint or index type"
        );
        Ok(s.bytes
            .chunks(s.stride)
            .map(|row| std::array::from_fn(|k| s.word(row, k)))
            .collect())
    }
    fn optional<const N: usize>(
        &mut self,
        attrs: &mut BTreeMap<String, usize>,
        name: &str,
    ) -> Result<Vec<[f32; N]>> {
        match attrs.remove(name) {
            Some(i) => self.floats(i, false, name == "POSITION"),
            None => Ok(vec![]),
        }
    }
    fn primitive(&mut self, shape: &Shape) -> Result<Primitive> {
        ensure!(
            shape.mode.is_none_or(|m| m == 4),
            "E_MODE_UNSUPPORTED: triangle list required"
        );
        for attributes in std::iter::once(&shape.attributes).chain(&shape.targets) {
            for &id in attributes.0.values() {
                self.check_view(id, Some(34962))?;
            }
        }
        let mut attrs = shape.attributes.0.clone();
        let mut p = Primitive {
            positions: self.floats(
                attrs
                    .remove("POSITION")
                    .context("E_MESH: missing positions")?,
                false,
                true,
            )?,
            normals: self.optional(&mut attrs, "NORMAL")?,
            tangents: self.optional(&mut attrs, "TANGENT")?,
            material: shape.material,
            ..Default::default()
        };
        if let Some(i) = shape.indices {
            self.check_view(i, Some(34963))?;
            p.indices = self.unsigned::<1>(i)?.into_flattened();
        }
        for i in 0.. {
            let Some(id) = attrs.remove(&format!("TEXCOORD_{i}")) else {
                break;
            };
            let uv = self.floats(id, true, false)?;
            if i == 0 {
                p.uvs = uv;
            } else {
                p.extra_uvs.push(uv);
            }
        }
        for i in 0.. {
            let Some(j) = attrs.remove(&format!("JOINTS_{i}")) else {
                break;
            };
            let w = attrs
                .remove(&format!("WEIGHTS_{i}"))
                .context("E_SKIN: missing weights")?;
            p.influences.push(Influences {
                joints: self
                    .unsigned::<4>(j)?
                    .into_iter()
                    .map(|row| row.map(|v| v as u16))
                    .collect(),
                weights: self.floats(w, true, false)?,
            });
        }
        ensure!(
            attrs.is_empty(),
            "E_FORMAT: unsupported or discontinuous attribute set {:?}",
            attrs.keys()
        );
        for target in &shape.targets {
            let mut values = target.0.clone();
            p.morphs.push(Morph {
                positions: self.optional(&mut values, "POSITION")?,
                normals: self.optional(&mut values, "NORMAL")?,
                tangents: self.optional(&mut values, "TANGENT")?,
            });
            ensure!(values.is_empty(), "E_MORPH: unsupported target");
        }
        Ok(p)
    }
    fn clip(&mut self, source: &Animation, nodes: &[Node], meshes: &[Mesh]) -> Result<Clip> {
        let mut tracks = Vec::new();
        let mut used = BTreeSet::new();
        for channel in &source.channels {
            let curve = get(&source.samplers, channel.sampler)?;
            used.insert(channel.sampler);
            let node = channel.target.node;
            get(nodes, node)?;
            let interpolation = curve.interpolation.unwrap_or_default();
            self.check_view(curve.input, None)?;
            self.check_view(curve.output, None)?;
            ensure!(
                get(&self.streams, curve.input)?.a.count <= 1_000_000,
                "E_LIMIT: key times"
            );
            let times = self.floats::<1>(curve.input, false, true)?.into_flattened();
            let values = match channel.target.path.as_str() {
                "translation" => {
                    TrackValues::Translation(self.floats(curve.output, false, false)?)
                }
                "rotation" => TrackValues::Rotation(self.floats(curve.output, false, false)?),
                "scale" => TrackValues::Scale(self.floats(curve.output, false, false)?),
                "weights" => {
                    let m = nodes[node].mesh.context("E_MORPH: missing mesh")?;
                    let width = get(meshes, m)?
                        .primitives
                        .first()
                        .context("E_MORPH: missing primitive")?
                        .morphs
                        .len();
                    let scalars = self
                        .floats::<1>(curve.output, true, false)?
                        .into_flattened();
                    ensure!(
                        width > 0
                            && scalars.len().is_multiple_of(width)
                            && scalars.len() / width
                                == times.len()
                                    * if interpolation == Interpolation::CubicSpline {
                                        3
                                    } else {
                                        1
                                    },
                        "E_MORPH: weight track width"
                    );
                    debit(
                        &mut self.left,
                        (scalars.len() / width) * size_of::<Vec<f32>>(),
                    )?;
                    TrackValues::Weights(scalars.chunks_exact(width).map(<[f32]>::to_vec).collect())
                }
                _ => bail!("E_ANIMATION: unsupported target"),
            };
            tracks.push(Track {
                node,
                times,
                interpolation,
                values,
            });
        }
        ensure!(
            used.len() == source.samplers.len(),
            "E_ANIMATION: unused sampler"
        );
        Ok(Clip {
            id: source.name.clone(),
            tracks,
        })
    }
}

fn wrap(code: Option<u32>) -> Result<Wrap> {
    Ok(match code {
        None | Some(10497) => Wrap::Repeat,
        Some(33071) => Wrap::ClampToEdge,
        Some(33648) => Wrap::MirroredRepeat,
        _ => bail!("E_SAMPLER: invalid wrap mode"),
    })
}

impl Sampling {
    fn decode(&self) -> Result<Sampler> {
        use Filter::{Linear, Nearest};
        let mag_filter = match self.mag_filter {
            None => None,
            Some(9728) => Some(Nearest),
            Some(9729) => Some(Linear),
            _ => bail!("E_SAMPLER: invalid magnification filter"),
        };
        let (min_filter, mip_filter) = match self.min_filter {
            None => (None, None),
            Some(9728) => (Some(Nearest), None),
            Some(9729) => (Some(Linear), None),
            Some(9984) => (Some(Nearest), Some(Nearest)),
            Some(9985) => (Some(Linear), Some(Nearest)),
            Some(9986) => (Some(Nearest), Some(Linear)),
            Some(9987) => (Some(Linear), Some(Linear)),
            _ => bail!("E_SAMPLER: invalid minification filter"),
        };
        Ok(Sampler {
            wrap_s: wrap(self.wrap_s)?,
            wrap_t: wrap(self.wrap_t)?,
            mag_filter,
            min_filter,
            mip_filter,
        })
    }
}

impl BundleMaterial {
    fn decode(&self, textures: &[TextureSlot]) -> Result<Material> {
        let slot =
            |source: Option<&Slot>, normal: bool, occlusion: bool| -> Result<Option<TextureSlot>> {
                let Some(s) = source else { return Ok(None) };
                ensure!(
                    (normal || s.scale.is_none()) && (occlusion || s.strength.is_none()),
                    "E_MATERIAL: texture parameter in incompatible slot"
                );
                let mut out = get(textures, s.index)?.clone();
                out.tex_coord = s.tex_coord;
                Ok(Some(out))
            };
        let p = self.pbr_metallic_roughness.as_ref();
        let base_color = p.and_then(|p| p.base_color_factor).unwrap_or([1.; 4]);
        let alpha_mode = match self.alpha_mode.as_deref() {
            None if base_color[3] == 1. => AlphaMode::Auto,
            None | Some("OPAQUE") => AlphaMode::Opaque,
            Some("MASK") => AlphaMode::Mask,
            Some("BLEND") => AlphaMode::Blend,
            _ => bail!("E_MATERIAL: invalid alpha mode"),
        };
        Ok(Material {
            id: self.name.clone(),
            base_color,
            metallic: p.and_then(|p| p.metallic_factor).unwrap_or(1.),
            roughness: p.and_then(|p| p.roughness_factor).unwrap_or(1.),
            surface: Surface {
                alpha_mode,
                alpha_cutoff: self.alpha_cutoff.unwrap_or(0.5),
                double_sided: self.double_sided,
                emissive: self.emissive_factor.unwrap_or([0.; 3]),
                normal_scale: self
                    .normal_texture
                    .as_ref()
                    .and_then(|v| v.scale)
                    .unwrap_or(1.),
                occlusion_strength: self
                    .occlusion_texture
                    .as_ref()
                    .and_then(|v| v.strength)
                    .unwrap_or(1.),
                base_color_texture: slot(
                    p.and_then(|p| p.base_color_texture.as_ref()),
                    false,
                    false,
                )?,
                metallic_roughness_texture: slot(
                    p.and_then(|p| p.metallic_roughness_texture.as_ref()),
                    false,
                    false,
                )?,
                normal_texture: slot(self.normal_texture.as_ref(), true, false)?,
                occlusion_texture: slot(self.occlusion_texture.as_ref(), false, true)?,
                emissive_texture: slot(self.emissive_texture.as_ref(), false, false)?,
            },
        })
    }
}

fn materials(doc: &Document, bin: &[u8], left: &mut usize) -> Result<Vec<Material>> {
    let mut images = Vec::new();
    for entry in &doc.images {
        let view = get(&doc.buffer_views, entry.buffer_view)?;
        ensure!(
            view.byte_stride.is_none() && view.target.is_none(),
            "E_IMAGE: unexpected vertex or index data"
        );
        let bytes = view.slice(bin)?;
        debit(left, bytes.len())?;
        let valid = match entry.mime_type.as_str() {
            "image/png" => {
                bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
                    && bytes.ends_with(b"\0\0\0\0IEND\xae\x42\x60\x82")
            }
            "image/jpeg" => bytes.starts_with(b"\xff\xd8\xff") && bytes.ends_with(b"\xff\xd9"),
            _ => false,
        };
        ensure!(valid, "E_IMAGE: expected embedded PNG or JPEG");
        let size = imagesize::blob_size(bytes).context("E_IMAGE: unreadable dimensions")?;
        ensure!(
            (1..=8192).contains(&size.width) && (1..=8192).contains(&size.height),
            "E_LIMIT: image dimensions"
        );
        debit(left, size.width * size.height * 4)?;
        images.push(Image {
            mime_type: entry.mime_type.clone(),
            bytes: bytes.into(),
        });
    }
    let samplers = doc
        .samplers
        .iter()
        .map(Sampling::decode)
        .collect::<Result<Vec<_>>>()?;
    let mut textures = Vec::new();
    for tex in &doc.textures {
        let sampler = match tex.sampler {
            Some(i) => *get(&samplers, i)?,
            None => Sampler::default(),
        };
        textures.push(TextureSlot {
            image: get(&images, tex.source)?.clone(),
            sampler,
            tex_coord: 0,
        });
    }
    doc.materials.iter().map(|m| m.decode(&textures)).collect()
}

fn nodes(doc: &Document, meshes: &[Mesh], left: &mut usize) -> Result<Vec<Node>> {
    let mut parents = vec![None; doc.nodes.len()];
    for (i, n) in doc.nodes.iter().enumerate() {
        for &child in &n.children {
            ensure!(
                parents
                    .get_mut(child)
                    .context("E_REFERENCE: child")?
                    .replace(i)
                    .is_none(),
                "E_HIERARCHY: multiple parents"
            );
        }
    }
    let mut roots = doc.scenes[0].nodes.clone();
    roots.sort_unstable();
    ensure!(
        roots.into_iter().eq(parents
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.is_none().then_some(i))),
        "E_HIERARCHY: invalid scene roots"
    );

    // Bound work on repeated instances independently from the byte budget.
    let mut work = 60_000_000;
    let costs: Vec<usize> = meshes
        .iter()
        .map(|m| {
            m.primitives.iter().fold(0usize, |cost, p| {
                cost.saturating_add(
                    p.positions
                        .len()
                        .saturating_mul(1 + p.morphs.len() + p.influences.len() * 4),
                )
            })
        })
        .collect();
    let mut out = Vec::new();
    for (i, n) in doc.nodes.iter().enumerate() {
        let defaults = match n.mesh {
            Some(m) => get(&doc.meshes, m)?.weights.as_ref(),
            None => None,
        };
        let weights = n.weights.as_ref().or(defaults);
        if let Some(w) = weights {
            debit(left, w.len() * 4)?;
        }
        if let Some(m) = n.mesh
            && (n.skin.is_some() || weights.is_some())
        {
            debit(&mut work, costs[m])?;
        }
        out.push(Node {
            id: n.name.clone(),
            parent: parents[i],
            mesh: n.mesh,
            skin: n.skin,
            weights: weights.cloned().unwrap_or_default(),
            translation: n.translation.unwrap_or_default(),
            rotation: n.rotation.unwrap_or([0., 0., 0., 1.]),
            scale: n.scale.unwrap_or([1.; 3]),
        });
    }
    Ok(out)
}

/// Decode a self-contained, single-scene GLB using the Ronin runtime profile.
/// Names identify resources within each table. Mesh weights become per-node
/// defaults. Morph channels are addressed by index, including named targets.
/// An omitted alpha mode with fully opaque factor maps to Forge's Auto mode.
/// PNG/JPEG bytes stay shared and encoded. Pixel decoding belongs to the renderer.
pub fn decode(bytes: &[u8]) -> Result<AssetBundle> {
    ensure!(
        (20..=MAX_BYTES).contains(&bytes.len())
            && bytes[..8] == *b"glTF\x02\0\0\0"
            && u32::from_le_bytes(bytes[8..12].try_into()?) as usize == bytes.len(),
        "E_GLB: invalid header, length or version"
    );
    let glb = gltf::binary::Glb::from_slice(bytes).context("E_GLB: malformed chunks")?;
    let raw = glb.bin.as_deref().unwrap_or_default();
    ensure!(
        glb.json.len() <= 16 * 1024 * 1024
            && glb.json.len().is_multiple_of(4)
            && raw.len().is_multiple_of(4)
            && 20 + glb.json.len() + glb.bin.as_ref().map_or(0, |b| 8 + b.len()) == bytes.len(),
        "E_GLB: unexpected chunk, alignment or size"
    );
    let doc: Document = serde_json::from_slice(&glb.json)
        .context("E_PROFILE: unsupported or malformed runtime GLB")?;
    ensure!(
        doc.asset.version == "2.0" && doc.asset.min_version.as_deref().is_none_or(|v| v == "2.0"),
        "E_VERSION: expected glTF 2.0"
    );
    ensure!(
        doc.scene == 0 && doc.scenes.len() == 1,
        "E_PROFILE: expected one default scene"
    );
    ensure!(doc.nodes.len() <= 100_000, "E_LIMIT: nodes");
    let bin = match doc.buffers.as_slice() {
        [] if glb.bin.is_none() => raw,
        [buffer]
            if buffer.byte_length > 0
                && buffer.byte_length <= raw.len()
                && raw.len() - buffer.byte_length <= 3
                && raw[buffer.byte_length..].iter().all(|&b| b == 0) =>
        {
            &raw[..buffer.byte_length]
        }
        _ => bail!("E_GLB: invalid embedded buffer"),
    };
    for view in &doc.buffer_views {
        view.slice(bin)?;
    }
    let revision = match &doc.extras {
        Some(metadata) => {
            ensure!(
                metadata.ronin.version == ronin_asset::VERSION,
                "E_VERSION: unsupported runtime asset"
            );
            metadata.ronin.revision.clone()
        }
        None => blake3::hash(bytes).to_hex().to_string(),
    };
    let mut bundle = AssetBundle {
        revision,
        ..Default::default()
    };
    let streams = doc
        .accessors
        .iter()
        .map(|a| Stream::new(&doc, bin, a))
        .collect::<Result<Vec<_>>>()?;
    let mut reader = Reader {
        streams,
        left: 2 * MAX_BYTES,
    };
    bundle.materials = materials(&doc, bin, &mut reader.left)?;
    for m in &doc.meshes {
        let primitives = m
            .primitives
            .iter()
            .map(|p| reader.primitive(p))
            .collect::<Result<Vec<_>>>()?;
        let count = primitives
            .first()
            .context("E_MESH: missing primitives")?
            .morphs
            .len();
        ensure!(
            m.weights
                .as_ref()
                .is_none_or(|v| v.len() == count && v.iter().all(|x| x.is_finite()))
                && m.extras
                    .as_ref()
                    .is_none_or(|e| e.target_names.len() == count),
            "E_MORPH: inconsistent target metadata"
        );
        bundle.meshes.push(Mesh {
            id: m.name.clone(),
            primitives,
        });
    }
    bundle.nodes = nodes(&doc, &bundle.meshes, &mut reader.left)?;
    for skin in &doc.skins {
        let inverse_bind_matrices = match skin.inverse_bind_matrices {
            Some(i) => {
                reader.check_view(i, None)?;
                reader.floats(i, false, false)?
            }
            None => vec![],
        };
        bundle.skins.push(Skin {
            id: skin.name.clone(),
            joints: skin.joints.clone(),
            skeleton: skin.skeleton,
            inverse_bind_matrices,
        });
    }
    for clip in &doc.animations {
        bundle
            .clips
            .push(reader.clip(clip, &bundle.nodes, &bundle.meshes)?);
    }
    bundle.validate()?;
    Ok(bundle)
}
