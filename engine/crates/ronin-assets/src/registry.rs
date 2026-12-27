//! The data, including collision and rendering resources, changes as one unit.
//! A frame holds an Arc cloned from the active bundle, never a borrowed slot.
use crate::{AssetId, EntityId, PartId, PreparedAsset, RevisionId, Tick};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

/// Process-local token. Only persistent IDs and revisions belong in saved data.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Handle {
    slot: usize,
    generation: u64,
}

impl Handle {
    fn fresh(slot: usize) -> Result<Self> {
        // A token must also distinguish forks of an application snapshot.
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let generation = NEXT
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| anyhow::anyhow!("E_LIMIT: handle generations"))?;
        Ok(Self { slot, generation })
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AssetDiff {
    pub asset_id: AssetId,
    pub previous: RevisionId,
    pub revision: RevisionId,
    pub changed: Vec<PartId>,
    pub added: Vec<PartId>,
    pub removed: Vec<PartId>,
    pub entities: Vec<EntityId>,
    pub tick: Tick,
    pub preparation_ns: u64,
    pub content_hash: String,
    pub validations: Vec<&'static str>,
    #[serde(skip)]
    pub handle: Handle,
}

type Digest = [u8; 32];
fn digest(value: &impl Serialize) -> Result<Digest> {
    let mut hasher = blake3::Hasher::new();
    serde_json::to_writer(&mut hasher, value)?;
    Ok(*hasher.finalize().as_bytes())
}

fn valid_id(id: &str) -> bool {
    !id.trim().is_empty() && !id.chars().any(char::is_control)
}

// Hash each resource once even if hundreds of nodes share it. Resolve node
// references through stable names so node reindexing alone is not an edit.
fn signatures(asset: &PreparedAsset) -> Result<BTreeMap<PartId, Digest>> {
    let b = &asset.bundle;
    let world = b.world_matrices(&b.nodes)?;
    let materials = b.materials.iter().map(digest).collect::<Result<Vec<_>>>()?;
    let mut levels = vec![Vec::new(); b.meshes.len()];
    for l in &b.lods {
        levels[l.mesh].push((l.level, l.ratio, l.triangles, &l.geometry));
    }
    let meshes = b
        .meshes
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let mats = m
                .primitives
                .iter()
                .map(|p| p.material.map(|k| materials[k]))
                .collect::<Vec<_>>();
            digest(&(m, mats, &levels[i]))
        })
        .collect::<Result<Vec<_>>>()?;
    let node_id = |index: usize| &b.nodes[index].id;
    let skins = b
        .skins
        .iter()
        .map(|s| {
            let joints = s.joints.iter().copied().map(node_id).collect::<Vec<_>>();
            digest(&(
                &s.id,
                s.skeleton.map(node_id),
                joints,
                &s.inverse_bind_matrices,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut colliders = vec![None; b.nodes.len()];
    for c in &b.colliders {
        colliders[c.node] = Some(&c.shape);
    }
    let mut motion = vec![Vec::new(); b.nodes.len()];
    for c in &b.clips {
        for t in &c.tracks {
            motion[t.node].push((&c.id, t.interpolation, &t.times, &t.values));
        }
    }
    b.nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let key = digest(&(
                n.parent.map(node_id),
                n.translation,
                n.rotation,
                n.scale,
                &n.weights,
                world[i],
                n.mesh.map(|k| meshes[k]),
                n.skin.map(|k| skins[k]),
                colliders[i],
                &motion[i],
            ))?;
            Ok((PartId(n.id.clone()), key))
        })
        .collect()
}

#[derive(Clone, Debug)]
struct Indexed {
    asset: PreparedAsset,
    hash: Digest,
    signatures: Arc<BTreeMap<PartId, Digest>>,
}

impl Indexed {
    fn prepare(asset: PreparedAsset) -> Result<Self> {
        let b = &asset.bundle;
        ensure!(
            valid_id(&asset.asset_id.0)
                && valid_id(&asset.revision.0)
                && asset.revision.0 == b.revision,
            "E_ID: asset or revision"
        );
        b.validate()?;
        ensure!(
            asset.bindings.len() == b.nodes.len()
                && b.nodes
                    .iter()
                    .enumerate()
                    .all(|(i, n)| valid_id(&n.id) && asset.bindings.get(n.id.as_str()) == Some(&i)),
            "E_ID: stale or invalid part map"
        );
        ensure!(
            asset.cpu.as_ref() == &crate::runtime::CpuAssets::prepare(b)?,
            "E_CPU_BINDINGS: cached buffers do not match the bundle"
        );
        let hash = digest(&**b)?;
        let signatures = Arc::new(signatures(&asset)?);
        Ok(Self {
            asset,
            hash,
            signatures,
        })
    }
}

#[derive(Clone, Debug)]
struct Entry {
    handle: Handle,
    current: Indexed,
    // A binding changed and changed back still invalidates a prepared plan.
    epoch: Arc<()>,
    users: BTreeSet<EntityId>,
    reverse: BTreeMap<PartId, BTreeSet<EntityId>>,
    history: BTreeMap<RevisionId, Digest>,
}

#[derive(Clone, Debug)]
pub struct SwapPlan {
    expected: Handle,
    epoch: Arc<()>,
    candidate: Indexed,
    diff: AssetDiff,
}

#[derive(Clone, Default, Debug)]
pub struct Registry {
    slots: Vec<Option<Entry>>,
    free: Vec<usize>,
    ids: BTreeMap<AssetId, Handle>,
    entities: BTreeMap<EntityId, (Handle, BTreeSet<PartId>)>,
    // This index owns no asset data. Remove each slot at the last unbind.
    content: BTreeMap<Digest, BTreeSet<usize>>,
    last_tick: Option<Tick>,
}

impl Registry {
    fn entry(&self, h: Handle) -> Result<&Entry> {
        self.slots
            .get(h.slot)
            .and_then(Option::as_ref)
            .filter(|e| e.handle == h)
            .context("E_HANDLE: released or superseded asset")
    }

    pub fn get(&self, h: Handle) -> Result<&PreparedAsset> {
        Ok(&self.entry(h)?.current.asset)
    }
    pub fn handle(&self, entity: &EntityId) -> Result<Handle> {
        self.entities
            .get(entity)
            .map(|b| b.0)
            .context("E_ENTITY: unbound instance")
    }
    pub fn lookup(&self, id: &AssetId) -> Result<Handle> {
        self.ids
            .get(id)
            .copied()
            .context("E_ASSET: unknown resource")
    }
    pub fn len(&self) -> usize {
        self.ids.len()
    }
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
    pub fn consumers(&self, h: Handle) -> Result<Vec<EntityId>> {
        Ok(self.entry(h)?.users.iter().cloned().collect())
    }
    pub fn dependents(&self, h: Handle, part: &PartId) -> Result<Vec<EntityId>> {
        let e = self.entry(h)?;
        ensure!(
            e.current.asset.bindings.contains_key(part),
            "E_PART: unknown part {part}"
        );
        Ok(e.reverse.get(part).into_iter().flatten().cloned().collect())
    }

    fn share(&mut self, slot: usize, data: &mut Indexed) {
        let slots = self.content.entry(data.hash).or_default();
        if let Some(&other) = slots.first() {
            let active = &self.slots[other].as_ref().unwrap().current;
            data.asset.bundle = Arc::clone(&active.asset.bundle);
            data.asset.cpu = Arc::clone(&active.asset.cpu);
            data.signatures = Arc::clone(&active.signatures);
        }
        slots.insert(slot);
    }

    fn forget(&mut self, slot: usize, hash: Digest) {
        let slots = self.content.get_mut(&hash).unwrap();
        slots.remove(&slot);
        if slots.is_empty() {
            self.content.remove(&hash);
        }
    }

    pub fn insert(&mut self, asset: PreparedAsset) -> Result<Handle> {
        let mut current = Indexed::prepare(asset)?;
        if let Some(&h) = self.ids.get(&current.asset.asset_id) {
            ensure!(
                self.entry(h)?.current.hash == current.hash,
                "E_REVISION_CONFLICT: stage a new revision"
            );
            return Ok(h);
        }
        let h = Handle::fresh(self.free.last().copied().unwrap_or(self.slots.len()))?;
        self.share(h.slot, &mut current);
        self.ids.insert(current.asset.asset_id.clone(), h);
        let history = BTreeMap::from([(current.asset.revision.clone(), current.hash)]);
        let entry = Entry {
            handle: h,
            current,
            epoch: Arc::new(()),
            users: BTreeSet::new(),
            reverse: BTreeMap::new(),
            history,
        };
        if let Some(i) = self.free.pop() {
            self.slots[i] = Some(entry);
        } else {
            self.slots.push(Some(entry));
        }
        Ok(h)
    }

    /// Bind one entity to a logical asset, with the stable parts it uses.
    /// An empty list is valid for an instance without part-specific state.
    pub fn bind(&mut self, h: Handle, entity: EntityId, parts: Vec<PartId>) -> Result<()> {
        let asset = self.get(h)?;
        ensure!(valid_id(&entity.0), "E_ID: invalid entity");
        ensure!(
            !self.entities.contains_key(&entity),
            "E_ENTITY: already bound {entity}"
        );
        let mut keys = BTreeSet::new();
        for part in parts {
            ensure!(
                valid_id(&part.0) && asset.bindings.contains_key(&part),
                "E_PART: unknown part {part}"
            );
            ensure!(keys.insert(part), "E_PART: duplicate binding");
        }
        let e = self.slots[h.slot].as_mut().unwrap();
        for key in &keys {
            e.reverse
                .entry(key.clone())
                .or_default()
                .insert(entity.clone());
        }
        e.users.insert(entity.clone());
        e.epoch = Arc::new(());
        self.entities.insert(entity, (h, keys));
        Ok(())
    }

    pub fn unbind(&mut self, entity: &EntityId) -> Result<()> {
        let (h, keys) = self
            .entities
            .remove(entity)
            .context("E_ENTITY: unbound instance")?;
        let e = self.slots[h.slot].as_mut().unwrap();
        e.users.remove(entity);
        for part in keys {
            let users = e.reverse.get_mut(&part).unwrap();
            users.remove(entity);
            if users.is_empty() {
                e.reverse.remove(&part);
            }
        }
        if e.users.is_empty() {
            let old = self.slots[h.slot].take().unwrap();
            self.ids.remove(&old.current.asset.asset_id);
            self.forget(h.slot, old.current.hash);
            self.free.push(h.slot);
        } else {
            e.epoch = Arc::new(());
        }
        Ok(())
    }

    pub fn stage(&self, asset: PreparedAsset) -> Result<SwapPlan> {
        let start = Instant::now();
        let expected = self.lookup(&asset.asset_id)?;
        let current = self.entry(expected)?;
        let old = &current.current;
        let blocked: BTreeMap<_, _> = current
            .reverse
            .iter()
            .filter(|(p, _)| !asset.bindings.contains_key(*p))
            .collect();
        ensure!(
            blocked.is_empty(),
            "E_PART_IN_USE: {}",
            serde_json::to_string(&blocked)?
        );
        let candidate = Indexed::prepare(asset)?;
        let next = &candidate.asset;
        ensure!(
            next.revision != old.asset.revision
                && current
                    .history
                    .get(&next.revision)
                    .is_none_or(|h| *h == candidate.hash),
            "E_REVISION_CONFLICT: expected a distinct immutable revision"
        );
        let mut removed = vec![];
        let mut changed = vec![];
        for (part, key) in old.signatures.iter() {
            match candidate.signatures.get(part) {
                None => removed.push(part.clone()),
                Some(new) if new != key => changed.push(part.clone()),
                _ => {}
            }
        }
        let added = candidate
            .signatures
            .keys()
            .filter(|p| !old.signatures.contains_key(*p))
            .cloned()
            .collect();
        let diff = AssetDiff {
            asset_id: next.asset_id.clone(),
            previous: old.asset.revision.clone(),
            revision: next.revision.clone(),
            removed,
            added,
            changed,
            entities: current.users.iter().cloned().collect(),
            preparation_ns: start.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64,
            content_hash: blake3::Hash::from_bytes(candidate.hash)
                .to_hex()
                .to_string(),
            validations: vec!["bundle", "part_bindings", "dependents", "revision"],
            handle: expected,
            tick: 0,
        };
        Ok(SwapPlan {
            expected,
            epoch: Arc::clone(&current.epoch),
            candidate,
            diff,
        })
    }

    pub fn commit_at_tick(&mut self, plan: SwapPlan, tick: Tick) -> Result<AssetDiff> {
        let SwapPlan {
            expected,
            epoch,
            mut candidate,
            mut diff,
        } = plan;
        let e = self
            .entry(expected)
            .map_err(|_| anyhow::anyhow!("E_STALE_PLAN: asset changed"))?;
        ensure!(
            Arc::ptr_eq(&epoch, &e.epoch),
            "E_STALE_PLAN: bindings changed"
        );
        ensure!(
            self.last_tick.is_none_or(|last| tick >= last),
            "E_STALE_PLAN: tick precedes publication"
        );
        let old_hash = e.current.hash;
        let h = Handle::fresh(expected.slot)?;
        // No fallible work past this point. Exclusive access publishes the
        // complete resource and all referencing handles together.
        self.forget(h.slot, old_hash);
        self.share(h.slot, &mut candidate);
        let e = self.slots[h.slot].as_mut().unwrap();
        e.handle = h;
        e.epoch = Arc::new(());
        e.history
            .insert(candidate.asset.revision.clone(), candidate.hash);
        e.current = candidate;
        self.ids.insert(diff.asset_id.clone(), h);
        for id in &e.users {
            self.entities.get_mut(id).unwrap().0 = h;
        }
        self.last_tick = Some(tick);
        diff.tick = tick;
        diff.handle = h;
        diff.validations.push("activation");
        Ok(diff)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ronin_asset::{
        AssetBundle, Mesh, Node, Primitive,
        collision::{Collider, Shape},
    };

    fn chest(rev: &str, width: f32, hinge: bool) -> Result<PreparedAsset> {
        let mut b = AssetBundle {
            revision: rev.into(),
            meshes: vec![Mesh {
                id: "box".into(),
                primitives: vec![Primitive {
                    positions: vec![[0., 0., 0.], [width, 0., 0.], [0., 1., 0.]],
                    ..Default::default()
                }],
            }],
            nodes: vec![Node {
                id: "lid".into(),
                mesh: Some(0),
                ..Default::default()
            }],
            colliders: vec![Collider {
                node: 0,
                shape: Shape::Box {
                    center: [0.; 3],
                    half_extents: [width / 2., 0.5, 0.1],
                },
            }],
            ..Default::default()
        };
        if hinge {
            b.nodes.push(Node {
                id: "hinge".into(),
                ..Default::default()
            });
        }
        PreparedAsset::new("chest".into(), b)
    }

    #[test]
    fn publication_updates_all_users_and_retains_the_previous_frame() -> Result<()> {
        let mut reg = Registry::default();
        let h = reg.insert(chest("a", 1., true)?)?;
        let frame = Arc::clone(&reg.get(h)?.bundle);
        let left = EntityId::from("left");
        let right = EntityId::from("right");
        let hinge = PartId::from("hinge");
        reg.bind(h, left.clone(), vec![hinge.clone()])?;
        reg.bind(h, right.clone(), vec![hinge.clone()])?;
        assert_eq!(reg.dependents(h, &hinge)?, [left.clone(), right.clone()]);
        let err = reg.stage(chest("bad", 2., false)?).unwrap_err().to_string();
        assert!(
            err.starts_with("E_PART_IN_USE")
                && err.contains("left")
                && err.contains("right")
                && err.contains("hinge")
        );
        assert_eq!(reg.handle(&left)?, h);
        let plan = reg.stage(chest("b", 2., true)?)?;
        assert!(Arc::ptr_eq(&reg.get(h)?.bundle, &frame));
        let delta = reg.commit_at_tick(plan, 24)?;
        assert_eq!(delta.changed, [PartId::from("lid")]);
        assert_eq!(delta.tick, 24);
        assert_eq!(delta.entities, [left.clone(), right.clone()]);
        assert_eq!(reg.handle(&left)?, delta.handle);
        assert_eq!(reg.handle(&right)?, delta.handle);
        assert!(reg.get(h).is_err());
        let active = &reg.get(delta.handle)?.bundle;
        assert_eq!(active.meshes[0].primitives[0].positions[1][0], 2.);
        assert_ne!(active.colliders, frame.colliders);
        assert_eq!(frame.revision, "a");
        assert_eq!(frame.meshes[0].primitives[0].positions[1][0], 1.);
        assert_eq!(Arc::strong_count(&frame), 1);
        let trace = serde_json::to_value(delta)?;
        assert!(trace.get("handle").is_none());
        assert_eq!(trace["previous"], "a");
        assert_eq!(trace["revision"], "b");
        Ok(())
    }

    #[test]
    fn shared_content_releases_only_after_final_consumer_and_frame() -> Result<()> {
        let mut reg = Registry::default();
        let first = reg.insert(chest("a", 1., true)?)?;
        assert_eq!(first, reg.insert(chest("a", 1., true)?)?);
        let mut alias = chest("a", 1., true)?;
        alias.asset_id = AssetId::from("box");
        let second = reg.insert(alias)?;
        assert_ne!(first, second);
        assert!(Arc::ptr_eq(
            &reg.get(first)?.bundle,
            &reg.get(second)?.bundle
        ));
        let frame = Arc::clone(&reg.get(first)?.bundle);
        let weak = Arc::downgrade(&frame);
        reg.bind(first, "e0".into(), vec![])?;
        reg.bind(first, "e1".into(), vec![])?;
        reg.bind(second, "e2".into(), vec![])?;
        reg.unbind(&"e0".into())?;
        assert_eq!(reg.consumers(first)?, [EntityId::from("e1")]);
        reg.unbind(&"e1".into())?;
        assert!(reg.get(first).is_err());
        reg.unbind(&"e2".into())?;
        assert!(reg.is_empty() && reg.content.is_empty());
        assert!(weak.upgrade().is_some());
        drop(frame);
        assert!(weak.upgrade().is_none());
        let fresh = reg.insert(chest("a", 1., true)?)?;
        assert_eq!(fresh.slot, second.slot);
        assert_ne!(fresh, second);
        assert!(reg.get(second).is_err());
        Ok(())
    }

    #[test]
    fn invalid_ids_and_malformed_maps_never_publish() -> Result<()> {
        let mut reg = Registry::default();
        let mut wrong = chest("a", 1., true)?;
        wrong.bindings.insert("hinge".into(), 0);
        assert!(reg.insert(wrong).is_err());
        let mut wrong = chest("a", 1., true)?;
        wrong.revision = "b".into();
        assert!(reg.insert(wrong).is_err());
        assert!(reg.is_empty());
        let h = reg.insert(chest("a", 1., true)?)?;
        assert!(reg.insert(chest("a", 1.5, true)?).is_err());
        assert!(reg.bind(h, " ".into(), vec![]).is_err());
        assert!(
            reg.bind(h, "x".into(), vec!["hinge".into(), "unknown".into()])
                .is_err()
        );
        assert!(reg.dependents(h, &"hinge".into())?.is_empty());
        reg.bind(h, "x".into(), vec![])?;
        assert!(reg.bind(h, "x".into(), vec![]).is_err());
        let d = reg.commit_at_tick(reg.stage(chest("b", 1., false)?)?, 0)?;
        assert_eq!(d.removed, [PartId::from("hinge")]);
        assert!(d.changed.is_empty());
        assert!(reg.stage(chest("a", 2., true)?).is_err());
        Ok(())
    }

    #[test]
    fn stale_revision_binding_and_clock_reject_before_mutation() -> Result<()> {
        let mut reg = Registry::default();
        let h = reg.insert(chest("a", 1., true)?)?;
        reg.bind(h, "a".into(), vec![])?;
        let obsolete = reg.stage(chest("b", 1., false)?)?;
        reg.bind(h, "b".into(), vec!["hinge".into()])?;
        reg.unbind(&"b".into())?;
        let err = reg.commit_at_tick(obsolete, 8).unwrap_err();
        assert!(err.to_string().starts_with("E_STALE_PLAN"));
        let first = reg.stage(chest("b", 1., false)?)?;
        let second = reg.stage(chest("c", 3., true)?)?;
        let next = reg.commit_at_tick(first, 10)?.handle;
        assert!(reg.commit_at_tick(second, 11).is_err());
        let rollback = reg.stage(chest("a", 1., true)?)?;
        assert!(reg.commit_at_tick(rollback.clone(), 9).is_err());
        assert_eq!(reg.handle(&"a".into())?, next);
        let mut fork = reg.clone();
        let delta = fork.commit_at_tick(rollback, 11)?;
        assert_eq!(delta.added, [PartId::from("hinge")]);
        assert!(reg.get(delta.handle).is_err());
        assert_eq!(reg.get(next)?.revision, RevisionId::from("b"));
        Ok(())
    }
}
