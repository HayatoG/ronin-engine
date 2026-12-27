//! R09 compares asset-space positions from the Forge evaluator, the actual
//! renderer CPU geometry path and an independent WGSL morph + skinning pass.
//! Readback is requested only by explicit verification.
mod compute;
use crate::{Renderer, extract::geometry};
use anyhow::{Context, Result, ensure};
use compute::{Compute, Inputs};
use glam::{Mat4, Vec3};
use ronin_asset::{AssetBundle, Node, Primitive};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const TOLERANCE_M: f32 = 1e-5;

fn distance(a: Vec3, b: Vec3, source: &str, vertex: usize) -> Result<f32> {
    let error = a.distance(b);
    ensure!(
        error.is_finite() && error <= TOLERANCE_M,
        "E_SKIN_MISMATCH: {source} vertex {vertex}, {error} m exceeds {TOLERANCE_M} m"
    );
    Ok(error)
}

struct Sample<'a> {
    bundle: &'a AssetBundle,
    nodes: &'a [Node],
    matrices: Vec<[f32; 16]>,
}

impl Sample<'_> {
    fn compare(
        &self,
        node: usize,
        index: usize,
        p: &Primitive,
        positions: &[[f32; 4]],
    ) -> Result<Value> {
        let reference = self.bundle.deformed_positions(self.nodes, node, index)?;
        ensure!(
            positions.len() == reference.len(),
            "E_SKIN_MISMATCH: vertex count"
        );
        let mut gpu_error = 0.0_f32;
        for (i, (point, &expected)) in positions.iter().zip(&reference).enumerate() {
            let [x, y, z, _] = *point;
            gpu_error = gpu_error.max(distance(
                Vec3::new(x, y, z),
                expected.into(),
                "GPU vs Forge",
                i,
            )?);
        }
        let n = &self.nodes[node];
        let pose = geometry::Deform {
            bundle: self.bundle,
            nodes: self.nodes,
            matrices: &self.matrices,
            node,
            primitive: index,
        };
        let dynamic = n.skin.is_some() || !p.morphs.is_empty();
        let uv = p
            .material
            .and_then(|m| self.bundle.materials[m].surface.slots().next())
            .map_or(0, |slot| slot.tex_coord);
        let geometry = geometry::build(p, uv, dynamic.then_some(pose))?;
        let model = if n.skin.is_some() {
            Mat4::IDENTITY
        } else {
            Mat4::from_cols_array(&self.matrices[node])
        };
        let mut cpu_error = 0.0_f32;
        let mut cross_error = 0.0_f32;
        // Missing normals/tangents can split indexed vertices at each corner.
        // Compare each submitted corner to its original source index.
        ensure!(
            geometry.indices.len()
                == if p.indices.is_empty() {
                    p.positions.len()
                } else {
                    p.indices.len()
                },
            "E_SKIN_MISMATCH: draw index count"
        );
        for (corner, &submitted) in geometry.indices.iter().enumerate() {
            let source = p.indices.get(corner).map_or(corner, |&i| i as usize);
            let cpu = model.transform_point3(geometry.vertices[submitted as usize].position.into());
            let [x, y, z, _] = positions[source];
            cpu_error = cpu_error.max(distance(
                cpu,
                reference[source].into(),
                "renderer CPU vs Forge",
                source,
            )?);
            cross_error = cross_error.max(distance(
                cpu,
                Vec3::new(x, y, z),
                "renderer CPU vs GPU",
                source,
            )?);
        }
        Ok(json!({
            "node":n.id,"primitive":index,"skin":n.skin.map(|i|&self.bundle.skins[i].id),
            "morphs":p.morphs.len(),"weight_sets":p.influences.len(),
            "vertices":reference.len(),"submitted_corners":geometry.indices.len(),
            "gpu_forge_error_m":gpu_error,"cpu_forge_error_m":cpu_error,"cpu_gpu_error_m":cross_error,
            "max_error_m":gpu_error.max(cpu_error).max(cross_error)
        }))
    }
}

fn attachment<'a>(nodes: &'a [Node], index: usize, joints: &BTreeSet<usize>) -> Option<&'a str> {
    let mut current = Some(index);
    while let Some(i) = current {
        if joints.contains(&i) {
            return Some(&nodes[i].id);
        }
        current = nodes[i].parent;
    }
    None
}

/// Check rest once and start, midpoint and end of every clip. No GPU readback
/// takes place during normal drawing. Fail the check if there is no pose to test.
pub fn verify(renderer: &Renderer, bundle: &AssetBundle) -> Result<Value> {
    bundle.validate()?;
    let compute = Compute::new(&renderer.device)?;
    let joints = bundle
        .skins
        .iter()
        .flat_map(|s| s.joints.iter().copied())
        .collect::<BTreeSet<_>>();
    let mut accessories = BTreeSet::new();
    let mut poses = vec![(None, "rest", 0.)];
    for (index, clip) in bundle.clips.iter().enumerate() {
        for (phase, weight) in [("start", 0.), ("middle", 0.5), ("end", 1.)] {
            poses.push((Some(index), phase, weight * clip.duration()));
        }
    }
    let mut samples = vec![];
    let mut vertices = 0;
    let mut max_error = 0_f64;
    for &(clip, phase, time) in &poses {
        let nodes = match clip {
            Some(c) => bundle.sample(c, time)?,
            None => bundle.nodes.clone(),
        };
        let pose = Sample {
            nodes: &nodes,
            matrices: bundle.world_matrices(&nodes)?,
            bundle,
        };
        let mut inputs = Inputs::new(&renderer.device, &nodes)?;
        let mut runs = vec![];
        for (node, n) in nodes.iter().enumerate() {
            let Some(mesh) = n.mesh else { continue };
            let joint = if n.skin.is_none() {
                attachment(&nodes, node, &joints)
            } else {
                None
            };
            for (index, p) in bundle.meshes[mesh].primitives.iter().enumerate() {
                if n.skin.is_none() && p.morphs.is_empty() && joint.is_none() {
                    continue;
                }
                if joint.is_some() {
                    accessories.insert(n.id.clone());
                }
                let range = inputs.add(p, node, &n.weights, n.skin.map(|s| &bundle.skins[s]))?;
                runs.push((node, index, p, range, joint));
            }
        }
        ensure!(
            !runs.is_empty(),
            "E_SKIN: no skinned, morphed or attached vertices"
        );
        let gpu = compute.evaluate(renderer, &inputs)?;
        vertices += gpu.len();
        for (node, index, p, range, joint) in runs {
            let mut row = pose.compare(node, index, p, &gpu[range]).with_context(|| {
                format!(
                    "E_SKIN_MISMATCH: {}/{index} {phase} {time}s",
                    nodes[node].id
                )
            })?;
            row["clip"] = json!(clip.map(|c| &bundle.clips[c].id));
            row["phase"] = json!(phase);
            row["time_s"] = json!(time);
            row["attached_to"] = json!(joint);
            max_error = max_error.max(row["max_error_m"].as_f64().unwrap());
            samples.push(row);
        }
    }
    let info = renderer.adapter.get_info();
    Ok(
        json!({"ok":true,"backend":format!("{:?}",info.backend),"device":info.name,
        "revision":bundle.revision,"tolerance_m":TOLERANCE_M,"max_error_m":max_error,
        "clips":bundle.clips.len(),"poses":poses.len(),"vertices":vertices,"accessories":accessories,
        "samples":samples}),
    )
}

#[cfg(test)]
mod tests;
