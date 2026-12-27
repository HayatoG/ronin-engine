//! Named tracks resolve to stable part IDs only at build time.
use anyhow::{Context, Result, ensure};
use glam::Mat4;
use ronin_asset::{AssetBundle, Clip, Interpolation, Skin, Track, TrackValues};
use ronin_document::recipe::{Curve, Keys, Recipe};

fn index(bundle: &AssetBundle, id: &str) -> Result<usize> {
    bundle
        .nodes
        .iter()
        .position(|n| n.id == id)
        .with_context(|| format!("E_REFERENCE: part {id}"))
}

pub fn apply_clips(bundle: &mut AssetBundle, recipe: &Recipe) -> Result<()> {
    let mut clips = vec![];
    for (id, channels) in &recipe.clips {
        ensure!(
            !id.is_empty() && !channels.is_empty(),
            "E_CONTRACT: empty animation"
        );
        let mut tracks = vec![];
        for c in channels {
            tracks.push(Track {
                node: index(bundle, &c.target)?,
                times: c.times.clone(),
                interpolation: match c.interpolation {
                    Curve::Step => Interpolation::Step,
                    Curve::Linear => Interpolation::Linear,
                    Curve::CubicSpline => Interpolation::CubicSpline,
                },
                values: match &c.values {
                    Keys::Rotation(v) => TrackValues::Rotation(v.clone()),
                    Keys::Translation(v) => TrackValues::Translation(v.clone()),
                    Keys::Scale(v) => TrackValues::Scale(v.clone()),
                    Keys::Weights(v) => TrackValues::Weights(v.clone()),
                },
            });
        }
        clips.push(Clip {
            id: id.clone(),
            tracks,
        });
    }
    bundle.clips = clips;
    Ok(())
}

/// Bind an existing hierarchy to a mesh whose vertex influences were supplied
/// explicitly. Inverse bind transforms are taken from the reference pose.
pub fn bind(
    bundle: &AssetBundle,
    mesh_node: &str,
    id: &str,
    joint_ids: &[&str],
) -> Result<AssetBundle> {
    let target = index(bundle, mesh_node)?;
    let mut staged = bundle.clone();
    let node = &staged.nodes[target];
    ensure!(
        node.mesh.is_some() && node.skin.is_none(),
        "E_SKIN: expected an unbound mesh"
    );
    let joints = joint_ids
        .iter()
        .map(|key| index(bundle, key))
        .collect::<Result<Vec<_>>>()?;
    let skeleton = *joints.first().context("E_SKIN: missing skeleton")?;
    let matrices = bundle.world_matrices(&bundle.nodes)?;
    let mut inverse_bind_matrices = vec![];
    for &j in &joints {
        let mut current = j;
        let mut budget = 256;
        while current != skeleton {
            ensure!(budget > 0, "E_SKIN: cyclic hierarchy");
            current = bundle.nodes[current]
                .parent
                .context("E_SKIN: detached joint")?;
            budget -= 1;
        }
        let global = Mat4::from_cols_array(&matrices[j]);
        ensure!(
            global.determinant().abs() > 1e-10,
            "E_SKIN: singular bind transform"
        );
        inverse_bind_matrices
            .push((global.inverse() * Mat4::from_cols_array(&matrices[target])).to_cols_array());
    }
    staged.nodes[target].skin = Some(staged.skins.len());
    staged.skins.push(Skin {
        id: id.into(),
        joints,
        skeleton: Some(skeleton),
        inverse_bind_matrices,
    });
    staged.revision = crate::hash(&serde_json::to_vec(&staged)?);
    staged.validate()?;
    Ok(staged)
}

/// Parent an unskinned, rigid leaf in the joint's local frame.
pub fn attach(
    bundle: &AssetBundle,
    part: &str,
    joint: &str,
    offset: [f32; 3],
) -> Result<AssetBundle> {
    let target = index(bundle, part)?;
    let joint = index(bundle, joint)?;
    let n = &bundle.nodes[target];
    ensure!(
        n.skin.is_none()
            && n.mesh.is_some()
            && !bundle.nodes.iter().any(|n| n.parent == Some(target))
            && !bundle.skins.iter().any(|s| s.joints.contains(&target)),
        "E_SKIN: rigid leaf required"
    );
    ensure!(
        bundle.skins.iter().any(|s| s.joints.contains(&joint)),
        "E_SKIN: target is not a joint"
    );
    let mut staged = bundle.clone();
    staged.nodes[target].parent = Some(joint);
    staged.nodes[target].translation = offset;
    staged.revision = crate::hash(&serde_json::to_vec(&staged)?);
    staged.validate()?;
    Ok(staged)
}
