//! Original wandering swordsman, authored in metres with a +Z facing rest
//! pose. The source GLB and the distributable pair use the regular Forge path.
mod costume;
mod geometry;
mod motion;

use anyhow::{Result, ensure};
use geometry::{Dye, Model, Point};
use glam::{Mat4, Vec3};
use ronin_asset::{AssetBundle, Influences, Morph, Node, Skin};
use ronin_forge::{
    bake::{self, BakeProfile},
    storage,
};
use serde_json::{Value, json};
use std::{fs, path::Path};

const HIP: f32 = 0.878;
const THIGH: f32 = 0.404;
const SHIN: f32 = 0.396;
const ANKLE: f32 = HIP - THIGH - SHIN;

fn node(
    b: &mut AssetBundle,
    name: &str,
    parent: Option<usize>,
    offset: Point,
    model: Option<Model>,
) -> usize {
    let mesh = model.map(|m| {
        b.meshes.push(m.finish(name));
        b.meshes.len() - 1
    });
    let id = b.nodes.len();
    b.nodes.push(Node {
        id: name.into(),
        parent,
        translation: offset,
        mesh,
        ..Default::default()
    });
    id
}

struct Side {
    arm: usize,
    forearm: usize,
    thigh: usize,
    shin: usize,
    foot: usize,
}
struct Rig {
    hips: usize,
    chest: usize,
    head: usize,
    scarf: usize,
    body: usize,
    limbs: [Side; 2],
}

fn bind(b: &mut AssetBundle, r: &Rig, root: usize) -> Result<()> {
    let mut joints = vec![r.hips, r.chest, r.head];
    for s in &r.limbs {
        joints.extend([s.arm, s.forearm, s.thigh, s.shin, s.foot]);
    }
    let rest = b.world_matrices(&b.nodes)?;
    let inverse_bind_matrices = joints
        .iter()
        .map(|&j| Mat4::from_cols_array(&rest[j]).inverse().to_cols_array())
        .collect();
    let body = &mut b.nodes[r.body];
    body.skin = Some(0);
    body.weights = vec![0.];
    b.skins.push(Skin {
        id: "Traveller".into(),
        joints,
        inverse_bind_matrices,
        skeleton: Some(root),
    });
    // The coat is authored in bind space. Its waist follows the pelvis,
    // its lapels follow the rib cage, and the chest expands on inhalation.
    for p in &mut b.meshes[body.mesh.unwrap()].primitives {
        let mut influence = Influences::default();
        let mut breath = Morph::default();
        for &[x, y, z] in &p.positions {
            let w = ((y - 0.955) / 0.18).clamp(0., 1.);
            influence.joints.push([0, 1, 0, 0]);
            influence.weights.push([1. - w, w, 0., 0.]);
            let expansion = (1. - ((y - 1.195) / 0.17).abs()).max(0.);
            breath
                .positions
                .push((Vec3::new(x * 0.022, 0.004, z * 0.052) * expansion).to_array());
        }
        p.influences.push(influence);
        p.morphs.push(breath);
    }
    Ok(())
}

pub fn glb() -> Result<Vec<u8>> {
    let mut b = AssetBundle {
        materials: Dye::materials(),
        ..Default::default()
    };
    let root = node(&mut b, "Root", None, [0.; 3], None);
    let hips = node(
        &mut b,
        "Pelvis",
        Some(root),
        [0., HIP, 0.],
        Some(costume::belt()),
    );
    let chest = node(
        &mut b,
        "Chest",
        Some(hips),
        [0., 1.12 - HIP, 0.],
        Some(costume::chest()),
    );
    let head = node(
        &mut b,
        "Head",
        Some(chest),
        [0., 0.26, 0.],
        Some(costume::head()),
    );
    node(
        &mut b,
        "Helmet",
        Some(head),
        [0., 0.198, 0.],
        Some(costume::hat()),
    );
    let scarf = node(
        &mut b,
        "Scarf",
        Some(chest),
        [-0.045, 0.224, -0.131],
        Some(costume::scarf()),
    );
    node(
        &mut b,
        "Katana",
        Some(chest),
        [0., 0., -0.199],
        Some(costume::sword()),
    );
    let limbs = [("Left", 1.), ("Right", -1.)].map(|(side, x)| {
        let arm = node(
            &mut b,
            &format!("{side}Arm"),
            Some(chest),
            [x * 0.202, 0.143, 0.],
            Some(costume::sleeve(x)),
        );
        let forearm = node(
            &mut b,
            &format!("{side}Forearm"),
            Some(arm),
            [x * 0.057, -0.265, 0.016],
            Some(costume::hand(x)),
        );
        let thigh = node(
            &mut b,
            &format!("{side}Thigh"),
            Some(hips),
            [x * 0.112, 0., 0.],
            Some(costume::trousers(x)),
        );
        let shin = node(
            &mut b,
            &format!("{side}Shin"),
            Some(thigh),
            [0., -THIGH, 0.],
            Some(costume::shin(x)),
        );
        let foot = node(
            &mut b,
            &format!("{side}Foot"),
            Some(shin),
            [0., -SHIN, 0.],
            Some(costume::foot(x)),
        );
        Side {
            arm,
            forearm,
            thigh,
            shin,
            foot,
        }
    });
    let body = node(&mut b, "Body", None, [0.; 3], Some(costume::coat()));
    let rig = Rig {
        hips,
        chest,
        head,
        scarf,
        body,
        limbs,
    };
    bind(&mut b, &rig, root)?;
    b.clips = motion::clips(&rig);
    b.revision = format!("rev_{}", ronin_forge::hash(&serde_json::to_vec(&b)?));
    ronin_gltf::encode(&b)
}

/// Install inside the new project's private staging directory.
pub fn install(root: &Path) -> Result<Value> {
    install_source(root, &glb()?)
}

/// Bake the supplied avatar in the same private project staging area.
/// Copies of a recorded example must use its exact authored source bytes.
pub fn install_source(root: &Path, bytes: &[u8]) -> Result<Value> {
    let source = "assets/source/ronin.glb";
    let out = "assets/runtime/ronin";
    ensure!(
        fs::symlink_metadata(root.join(out)).is_err(),
        "E_CONFLICT: existing avatar"
    );
    storage::publish(&root.join(source), bytes, false)?;
    bake::publish(
        &root.join(source),
        &BakeProfile::named("game-character")?,
        &root.join(out),
    )?;
    Ok(
        json!({"id":"ronin","source":source,"source_hash":ronin_forge::hash(bytes),
        "profile":"game-character","license":"LicenseRef-Ronin-Local",
        "glb":format!("{out}/model.glb"),"manifest":format!("{out}/model.ronin.json")}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::HeroSource;
    use ronin_assets::AssetSource;

    #[test]
    fn original_source_bakes_to_the_installed_character() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let entry = install(root)?;
        let read = |key: &str| fs::read(root.join(entry[key].as_str().unwrap()));
        let bytes = read("source")?;
        assert_eq!(entry["id"], "ronin");
        assert_eq!(entry["source_hash"], ronin_forge::hash(&bytes));
        assert_eq!(bytes, glb()?);
        let source = HeroSource::from_glb(&bytes)?.prepare("ronin".into())?;
        let runtime = ronin_asset_io::load(&read("glb")?, &read("manifest")?)?;
        assert!(crate::same_content(&source.bundle, &runtime));
        assert!(install(root).is_err());
        assert_eq!(bytes, read("source")?);
        Ok(())
    }

    #[test]
    fn in_place_cycles_keep_feet_planted_and_hat_bound() -> Result<()> {
        let b = ronin_asset_io::decode(&glb()?)?;
        let id = |name: &str| b.nodes.iter().position(|n| n.id == name).unwrap();
        let [left, right] = [id("LeftFoot"), id("RightFoot")];
        let body = id("Body");
        assert_eq!(b.nodes[id("Helmet")].parent, Some(id("Head")));
        assert_eq!(b.nodes[body].skin, Some(0));
        let bounds = b.node_bounds()?;
        let hat = bounds[id("Helmet")].unwrap();
        assert!((hat.max[1] - 1.75).abs() < 0.01);
        assert!(hat.max[0] - hat.min[0] > 0.65);
        assert!((bounds[left].unwrap().min[1]).abs() < 1e-5);
        let [idle, walk] =
            ["idle", "walk"].map(|name| b.clips.iter().position(|c| c.id == name).unwrap());
        assert_eq!(b.clips[walk].duration(), 1.);
        assert_eq!(b.clips[idle].duration(), 3.);
        for clip in [walk, idle] {
            assert_eq!(
                b.sample(clip, 0.)?,
                b.sample(clip, b.clips[clip].duration())?
            );
        }
        assert_ne!(
            b.sample(idle, 0.)?[body].weights,
            b.sample(idle, 1.5)?[body].weights
        );
        for tick in 0..=60 {
            let pose = b.sample(walk, tick as f32 / 60.)?;
            let world = b.world_matrices(&pose)?;
            let point =
                |i: usize| Mat4::from_cols_array(&world[i]).transform_point3(Vec3::NEG_Y * ANKLE);
            assert_eq!(pose[id("Root")].translation, [0.; 3]);
            let (l, r) = (point(left), point(right));
            assert!(l.y.min(r.y).abs() < 0.002, "{tick}: {l} {r}");
            match tick {
                0 => assert!(l.z - r.z > 0.5),
                15 => assert!(r.y > 0.1),
                30 => assert!(r.z - l.z > 0.5),
                45 => assert!(l.y > 0.1),
                _ => {}
            }
        }
        Ok(())
    }
}
