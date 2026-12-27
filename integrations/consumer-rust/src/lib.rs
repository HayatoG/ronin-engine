//! A consumer holds one immutable revision and two independent placements.
//! All fallible work finishes before the active snapshot is replaced.
#[cfg(any(
    all(feature = "runtime", feature = "authoring"),
    not(any(feature = "runtime", feature = "authoring"))
))]
compile_error!("enable exactly one of runtime or authoring");

mod source;
mod view;
use anyhow::{Context, Result, ensure};
use glam::Mat4;
use ronin_asset::{AssetBundle, pbr::AlphaMode};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

pub trait AssetConsumer {
    type Error;
    fn replace(&mut self, bundle: &AssetBundle) -> std::result::Result<(), Self::Error>;
}

#[derive(Clone, Debug, PartialEq)]
struct Instance {
    id: String,
    transform: Mat4,
    clip: String,
    phase: f32,
    anchor: String,
}

struct Scene {
    bundle: AssetBundle,
    nodes: BTreeMap<String, usize>,
    clips: BTreeMap<String, usize>,
    bindings: Value,
    textures: Value,
    levels: Value,
    bounds: Value,
}

impl Scene {
    fn prepare(mut bundle: AssetBundle) -> Result<Self> {
        ensure!(!bundle.revision.is_empty(), "E_REVISION: empty identity");
        let rest = bundle.node_bounds()?;
        ensure!(
            bundle.colliders.len() == bundle.nodes.iter().filter(|n| n.mesh.is_some()).count(),
            "E_COLLIDER: incomplete sample coverage"
        );
        ensure!(
            !bundle.lods.is_empty() && !bundle.clips.is_empty(),
            "E_PROFILE: missing levels or clips"
        );
        // Auto is an authoring hint. Compare the effective glTF alpha mode.
        for mat in &mut bundle.materials {
            if mat.surface.alpha_mode == AlphaMode::Auto {
                mat.surface.alpha_mode = if mat.base_color[3] < 1. {
                    AlphaMode::Blend
                } else {
                    AlphaMode::Opaque
                };
            }
        }
        let nodes = bundle
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.clone(), i))
            .collect();
        let clips = bundle
            .clips
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id.clone(), i))
            .collect();
        let mut bindings = json!({});
        let mut bounds = json!({});
        for (node, aabb) in bundle.nodes.iter().zip(rest) {
            let mesh = node.mesh.map(|m| &bundle.meshes[m]);
            bindings[&node.id] = json!({
                "parent":node.parent.map(|i|&bundle.nodes[i].id),
                "mesh":mesh.map(|m|&m.id),
                "skin":node.skin.map(|s|&bundle.skins[s].id),
                "materials":mesh.map(|m|m.primitives.iter().map(|p|p.material.map(|i|&bundle.materials[i].id)).collect::<Vec<_>>())
            });
            bounds[&node.id] = json!(aabb);
        }
        let mut levels = json!({});
        for l in &bundle.lods {
            let base = &bundle.meshes[l.mesh];
            let resolved = bundle.level_mesh(l.mesh, l.level)?;
            ensure!(
                base.id == resolved.id && l.triangles == resolved.triangles(),
                "E_REFERENCE: wrong level"
            );
            levels[&base.id][l.level.to_string()] = json!({"triangles":resolved.triangles(),
                "shares_base":std::ptr::eq(base,resolved),"bounds":resolved.bounds()?});
        }
        let textures = view::textures(&bundle)?;
        Ok(Self {
            bundle,
            nodes,
            clips,
            bindings,
            textures,
            levels,
            bounds,
        })
    }

    fn tracks(&self, id: &str) -> Vec<(&str, &str)> {
        let mut tracks: Vec<_> = self.bundle.clips[self.clips[id]]
            .tracks
            .iter()
            .map(|t| (self.bundle.nodes[t.node].id.as_str(), t.values.path()))
            .collect();
        tracks.sort_unstable();
        tracks
    }

    fn resolve(&self, i: &Instance) -> Result<Value> {
        let node = *self
            .nodes
            .get(&i.anchor)
            .with_context(|| format!("E_BINDING: missing node {}", i.anchor))?;
        let clip = *self
            .clips
            .get(&i.clip)
            .with_context(|| format!("E_BINDING: missing clip {}", i.clip))?;
        let pose = self
            .bundle
            .sample(clip, i.phase * self.bundle.clips[clip].duration())?;
        let world = self.bundle.world_matrices(&pose)?;
        let anchor = i.transform * Mat4::from_cols_array(&world[node]);
        Ok(
            json!({"id":i.id,"transform":i.transform.to_cols_array(),"clip":i.clip,"phase":i.phase,
            "anchor":i.anchor,"node_index":node,"anchor_world":anchor.to_cols_array()}),
        )
    }
}

pub struct Client {
    live: Arc<Scene>,
    instances: Vec<Instance>,
    last_change: Value,
}

impl Client {
    pub fn open(name: &str) -> Result<Self> {
        let live = Arc::new(Scene::prepare(source::load(name)?)?);
        let anchor = match name {
            "chest" => "lid",
            "hero" => "Helmet",
            _ => "gate",
        };
        let instances = (0..2)
            .map(|n| Instance {
                id: format!("{name}-{n}"),
                transform: Mat4::from_translation(glam::Vec3::X * (n as f32) * 3.),
                clip: live.bundle.clips[0].id.clone(),
                phase: 0.25 + n as f32 * 0.5,
                anchor: anchor.into(),
            })
            .collect();
        let client = Self {
            live,
            instances,
            last_change: Value::Null,
        };
        client.placements()?;
        Ok(client)
    }

    pub fn bundle(&self) -> &AssetBundle {
        &self.live.bundle
    }
    pub fn changes(&self) -> &Value {
        &self.last_change
    }

    fn placements(&self) -> Result<Vec<Value>> {
        self.instances
            .iter()
            .map(|i| self.live.resolve(i))
            .collect()
    }

    #[cfg(feature = "runtime")]
    pub fn replace_pair(&mut self, glb: &[u8], manifest: &[u8]) -> Result<()> {
        self.install(ronin_asset_io::load(glb, manifest)?)
    }

    fn install(&mut self, bundle: AssetBundle) -> Result<()> {
        let candidate = Arc::new(Scene::prepare(bundle)?);
        ensure!(
            self.bundle().revision != candidate.bundle.revision
                || self.bundle() == &candidate.bundle,
            "E_REVISION_CONFLICT: different data under the same revision"
        );
        let mut removed = vec![];
        let mut incompatible = vec![];
        for id in self.live.nodes.keys() {
            if !candidate.nodes.contains_key(id) {
                removed.push(id);
            } else if self.live.bindings[id] != candidate.bindings[id] {
                incompatible.push(id);
            }
        }
        let removed_clips: Vec<_> = self
            .live
            .clips
            .keys()
            .filter(|k| !candidate.clips.contains_key(*k))
            .collect();
        for instance in &self.instances {
            candidate.resolve(instance)?;
            ensure!(
                self.live.tracks(&instance.clip) == candidate.tracks(&instance.clip),
                "E_BINDING: incompatible clip {}",
                instance.clip
            );
            ensure!(
                !incompatible.contains(&&instance.anchor),
                "E_BINDING: incompatible anchor {}",
                instance.anchor
            );
        }
        let report = json!({"previous":self.bundle().revision,"current":candidate.bundle.revision,
            "removed":removed,"removed_clips":removed_clips,"incompatible":incompatible,
            "preserved":self.instances.iter().map(|i|&i.id).collect::<Vec<_>>()});
        (self.live, self.last_change) = (candidate, report);
        Ok(())
    }

    fn snapshot(&self) -> Result<Value> {
        let s = &self.live;
        Ok(
            json!({"bundle":s.bundle,"bounds":s.bounds,"bindings":s.bindings,"textures":s.textures,
            "levels":s.levels,"poses":view::poses(&s.bundle)?,"instances":self.placements()?}),
        )
    }
}

impl AssetConsumer for Client {
    type Error = anyhow::Error;
    fn replace(&mut self, bundle: &AssetBundle) -> Result<()> {
        self.install(bundle.clone())
    }
}

// Simulate a new revision with a changed material, a renamed decoration, a
// reparented latch and reordered nodes. Stable references survive reindexing.
fn chest_revision(client: &Client) -> Result<AssetBundle> {
    let id = |key: &str| {
        client
            .live
            .nodes
            .get(key)
            .copied()
            .context("missing chest part")
    };
    let mut b = client.bundle().clone();
    b.revision.push_str("-reload");
    b.materials[0].roughness = 0.9;
    b.nodes[id("keyhole")?].id = "new_keyhole".into();
    b.nodes[id("latch")?].parent = Some(id("base")?);
    let (lid, base) = (id("lid")?, id("base")?);
    b.nodes.swap(lid, base);
    let remap = |i| {
        if i == lid {
            base
        } else if i == base {
            lid
        } else {
            i
        }
    };
    for n in &mut b.nodes {
        n.parent = n.parent.map(remap);
    }
    for c in &mut b.colliders {
        c.node = remap(c.node);
    }
    for t in b.clips.iter_mut().flat_map(|c| &mut c.tracks) {
        t.node = remap(t.node);
    }
    Ok(b)
}

fn reload(client: &mut Client) -> Result<Value> {
    let before = client.placements()?;
    let new = chest_revision(client)?;
    client.replace(&new)?;
    let after = client.placements()?;
    for (a, b) in before.iter().zip(&after) {
        ensure!(
            a["node_index"] != b["node_index"] && a["anchor_world"] == b["anchor_world"],
            "E_BINDING: instance did not survive remapping"
        );
    }
    let active = Arc::clone(&client.live);
    let mut broken = new;
    broken.revision.push_str("-invalid");
    broken.colliders[0].node = usize::MAX;
    ensure!(
        client.replace(&broken).is_err()
            && Arc::ptr_eq(&client.live, &active)
            && client.placements()? == after,
        "E_RELOAD: invalid candidate changed the active scene"
    );
    Ok(
        json!({"changes":client.changes(),"before":before,"after":after,
        "invalid_rejected":true,"active":client.bundle().revision}),
    )
}

pub fn report() -> Result<Value> {
    let mut result = json!({});
    for name in source::CASES {
        let mut client = Client::open(name)?;
        result[name] = client.snapshot()?;
        if name == "chest" {
            result[name]["reload"] = reload(&mut client)?;
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
