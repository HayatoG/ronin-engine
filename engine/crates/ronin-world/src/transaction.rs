//! A private overlay touches only directly edited records. Cached parent
//! matrices let a local change propagate without scanning clean subtrees.
use super::{Command, EntityId, Global, Spawn, World, components};
use anyhow::{Context, Result, ensure};
use glam::Mat4;
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};

const MAX_DEPTH: usize = 256;
type Writes = BTreeMap<EntityId, Option<Spawn>>;

pub(super) struct Ready {
    writes: Writes,
    globals: Vec<(EntityId, Global)>,
}

fn edit<'a>(active: &World, writes: &'a mut Writes, id: EntityId) -> Result<&'a mut Spawn> {
    let row = match writes.entry(id) {
        Entry::Vacant(entry) => {
            let original = active.entity(entry.key())?.clone();
            entry.insert(Some(original))
        }
        Entry::Occupied(entry) => entry.into_mut(),
    };
    row.as_mut().context("E_ENTITY: despawned in this batch")
}

fn apply(active: &World, writes: &mut Writes, cmd: Command) -> Result<()> {
    match cmd {
        Command::Spawn(mut row) => {
            ensure!(components::valid(&row.id.0), "E_ID: invalid persistent ID");
            ensure!(
                !active.contains(&row.id) && !writes.contains_key(&row.id),
                "E_ID: duplicate {}",
                row.id
            );
            row.transform = row.transform.canonical()?;
            for (name, value) in &mut row.components {
                components::prepare(name, value)?;
            }
            writes.insert(row.id.clone(), Some(row));
        }
        Command::SetTransform(id, local) => {
            edit(active, writes, id)?.transform = local.canonical()?
        }
        Command::Reparent(id, parent) => edit(active, writes, id)?.parent = parent,
        Command::SetComponent(id, name, mut data) => {
            components::prepare(&name, &mut data)?;
            edit(active, writes, id)?.components.insert(name, data);
        }
        Command::RemoveComponent(id, name) => {
            ensure!(
                edit(active, writes, id)?.components.remove(&name).is_some(),
                "E_COMPONENT: missing {name}"
            );
        }
        Command::Despawn(id) => {
            ensure!(
                writes
                    .get(&id)
                    .map_or_else(|| active.contains(&id), Option::is_some),
                "E_ENTITY: unknown entity {id}"
            );
            writes.insert(id, None);
        }
    }
    Ok(())
}

fn lookup<'a>(active: &'a World, writes: &'a Writes, id: &EntityId) -> Option<&'a Spawn> {
    match writes.get(id) {
        Some(record) => record.as_ref(),
        None => active.entity(id).ok(),
    }
}

fn dirty(active: &World, writes: &Writes) -> Result<BTreeSet<EntityId>> {
    let mut pending = vec![];
    for (id, change) in writes {
        if let Some(record) = change {
            for target in record.references() {
                ensure!(
                    lookup(active, writes, &target).is_some(),
                    "E_REFERENCE: {id} requires {target}"
                );
            }
            if active
                .entity(id)
                .is_ok_and(|old| old.transform == record.transform && old.parent == record.parent)
            {
                continue;
            }
            pending.push(id.clone());
        } else {
            // Changed records are checked above against the final overlay.
            // Unchanged external references block deletion, never cascade.
            for dependent in active.incoming.get(id).into_iter().flatten() {
                ensure!(
                    writes.contains_key(dependent),
                    "E_ENTITY_IN_USE: {dependent} requires {id}"
                );
            }
        }
    }
    let mut affected = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !affected.insert(id.clone()) {
            continue;
        }
        // Newly spawned or reparented children already have their own seed.
        for child in active.children.get(&id).into_iter().flatten() {
            if lookup(active, writes, child).is_some_and(|e| e.parent.as_ref() == Some(&id)) {
                pending.push(child.clone());
            }
        }
    }
    Ok(affected)
}

pub(super) fn prepare(active: &World, commands: Vec<Command>) -> Result<Ready> {
    let mut writes = Writes::new();
    for command in commands {
        apply(active, &mut writes, command)?;
    }
    let affected = dirty(active, &writes)?;
    let mut resolved = BTreeMap::new();
    let mut globals = Vec::with_capacity(affected.len());
    for id in &affected {
        let mut path = Vec::new();
        let mut pending = Some(id);
        let mut seen = BTreeSet::new();
        let mut parent = Global {
            matrix: Mat4::IDENTITY,
            depth: 0,
        };
        while let Some(key) = pending {
            if let Some(&cached) = resolved.get(key) {
                parent = cached;
                break;
            }
            if !affected.contains(key) {
                parent = *active.get::<Global>(key)?;
                break;
            }
            ensure!(seen.insert(key), "E_CYCLE: parent cycle at {key}");
            ensure!(path.len() < MAX_DEPTH, "E_LIMIT: parent depth");
            let row = lookup(active, &writes, key).context("E_REFERENCE: missing parent")?;
            path.push(row);
            pending = row.parent.as_ref();
        }
        for row in path.into_iter().rev() {
            parent.depth += 1;
            ensure!(parent.depth <= MAX_DEPTH, "E_LIMIT: parent depth");
            parent.matrix *= row.transform.matrix()?;
            ensure!(
                parent.matrix.is_finite()
                    && parent.matrix.determinant() != 0.
                    && parent.matrix.inverse().is_finite(),
                "E_TRANSFORM: noninvertible global {}",
                row.id
            );
            resolved.insert(row.id.clone(), parent);
            globals.push((row.id.clone(), parent));
        }
    }
    Ok(Ready { writes, globals })
}

fn index<K: Ord>(map: &mut BTreeMap<K, BTreeSet<EntityId>>, key: K, id: &EntityId, add: bool) {
    if add {
        map.entry(key).or_default().insert(id.clone());
    } else if let Entry::Occupied(mut row) = map.entry(key) {
        row.get_mut().remove(id);
        if row.get().is_empty() {
            row.remove();
        }
    }
}

fn update(world: &mut World, record: &Spawn, add: bool) {
    if let Some(parent) = &record.parent {
        index(&mut world.children, parent.clone(), &record.id, add);
    }
    for target in record.references() {
        index(&mut world.incoming, target, &record.id, add);
    }
    for key in record.keys() {
        index(&mut world.index, key.to_owned(), &record.id, add);
    }
}

impl Ready {
    pub(super) fn publish(self, world: &mut World) {
        // No hooks or fallible validation after publication starts. ECS slots
        // remain stable across edits. Persistent IDs are the only public keys.
        for (id, record) in self.writes {
            let old = world.ids.get(&id).copied();
            // Movement never removes or reinstalls component and reference indices.
            if let (Some(entity), Some(new)) = (old, &record)
                && let Some(mut current) = world.ecs.get_mut::<Spawn>(entity)
                && current.parent == new.parent
                && current.components == new.components
            {
                if current.transform != new.transform {
                    current.transform = new.transform;
                }
                continue;
            }
            if let Some(entity) = old {
                let previous = world.ecs.entity_mut(entity).take::<Spawn>().unwrap();
                update(world, &previous, false);
            }
            if let Some(row) = record {
                update(world, &row, true);
                if let Some(entity) = old {
                    world.ecs.entity_mut(entity).insert(row);
                } else {
                    let entity = world.ecs.spawn(row).id();
                    world.ids.insert(id, entity);
                }
            } else if let Some(entity) = old {
                world.ecs.despawn(entity);
                world.ids.remove(&id);
            }
        }
        world.updated.clear();
        for (id, global) in self.globals {
            world.ecs.entity_mut(world.ids[&id]).insert(global);
            world.updated.push(id);
        }
    }
}
