//! Runtime cross-checks use the same typed resource table in tools and game.
use crate::Resolved;
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Vec3};
use ronin_assets::PreparedAsset;
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn bounds(asset: &PreparedAsset, world: Mat4) -> Result<Value> {
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for aabb in asset.bundle.node_bounds()?.into_iter().flatten() {
        for x in [aabb.min[0], aabb.max[0]] {
            for y in [aabb.min[1], aabb.max[1]] {
                for z in [aabb.min[2], aabb.max[2]] {
                    let point = world.transform_point3(Vec3::new(x, y, z));
                    ensure!(point.is_finite(), "E_BOUNDS");
                    lo = lo.min(point);
                    hi = hi.max(point);
                }
            }
        }
    }
    ensure!(
        lo.is_finite() && hi.is_finite(),
        "E_BOUNDS: no drawable mesh"
    );
    Ok(json!({"min":lo.to_array(),"max":hi.to_array()}))
}

/// A validated map in metres. Global bounds enclose each transformed node AABB.
pub fn map(scene: &Resolved, assets: &BTreeMap<String, PreparedAsset>) -> Result<Value> {
    let w = &scene.world;
    let mut entities = serde_json::Map::new();
    for id in w.query("Transform")? {
        let e = w.entity(&id)?;
        let m = w.global(&id)?;
        let render = e
            .components
            .get("Renderable")
            .and_then(|v| v["asset"].as_str());
        let asset = render
            .map(|k| {
                assets
                    .get(k)
                    .with_context(|| format!("E_REFERENCE: {id}.Renderable.asset {k}"))
            })
            .transpose()?;
        if e.components.contains_key("Surface") {
            ensure!(
                e.components
                    .get("Collider")
                    .is_some_and(|c| c["source"] == "asset"),
                "E_COMPONENT: {id}.Surface needs baked shapes"
            );
        }
        if let Some(a) = e.components.get("Animator") {
            let clip = a["clip"].as_str().context("E_REFERENCE: clip")?;
            ensure!(
                asset.is_some_and(|v| v.bundle.clips.iter().any(|c| c.id == clip)),
                "E_REFERENCE: {id}.Animator.clip {clip}"
            );
        }
        if e.components
            .get("Collider")
            .is_some_and(|v| v["source"] == "asset")
        {
            ensure!(
                asset.is_some_and(|v| !v.bundle.colliders.is_empty()),
                "E_REFERENCE: {id}.Collider.source needs baked shapes"
            );
        }
        ensure!(
            !e.components.contains_key("RigidBody") || e.components.contains_key("Collider"),
            "E_COMPONENT: {id} needs Collider"
        );
        let mut data = json!({"id":id,"parent":e.parent,"position":m.w_axis.truncate().to_array(),"transform":e.transform,
            "world":m.to_cols_array(),"components":e.components,"origins":scene.origins[&id.0],
            "asset":render,"revision":asset.map(|a|&a.revision),"bounds":null});
        if let Some(resource) = asset {
            data["bounds"] = bounds(resource, m)?;
            data["collider_count"] = json!(resource.cpu.colliders.len());
        }
        entities.insert(id.0, data);
    }
    Ok(Value::Object(entities))
}
