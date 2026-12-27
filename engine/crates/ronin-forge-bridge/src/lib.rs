//! Compare the four M12 authoring fixtures to the shipped GLB/manifest pairs.
//! Runtime decoding belongs to ronin-asset-io. Only the authoring path bakes.
pub mod avatar;
pub mod editor;
pub mod source;
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Vec3};
use ronin_asset::{AssetBundle, Material, collision::Shape, pbr::AlphaMode};
use ronin_forge::bake::{BakeProfile, bake};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub const ASSET_VERSION: u32 = ronin_asset::VERSION;
const CASES: [&str; 4] = ["chest", "door", "narrow", "hero"];
const EPSILON: f32 = 1e-5;

fn examples(name: &str) -> Result<PathBuf> {
    ensure!(CASES.contains(&name), "E_REFERENCE: unknown Forge fixture");
    Ok(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples"))
}

fn profile(name: &str) -> &'static str {
    if name == "hero" {
        "game-character"
    } else {
        "game-static"
    }
}

/// In-process check of an authored source against its runtime revision.
pub fn prepare_input(source: &Path, profile: &str) -> Result<AssetBundle> {
    bake(source, &BakeProfile::named(profile)?)
}

/// Bake directly to AssetBundle. The authored hero's input is the original
/// analytic fixture, never the model read by the distribution path.
pub fn native(name: &str) -> Result<AssetBundle> {
    let root = examples(name)?;
    let options = BakeProfile::named(profile(name))?;
    if name == "hero" {
        let bytes = ronin_fixtures::generate()?
            .remove("hero.glb")
            .context("E_REFERENCE: missing analytic hero")?;
        let input = ronin_asset_io::decode(&bytes)?;
        return Ok(ronin_forge::bake::prepare(input, &options)?.0);
    }
    let folder = if name == "chest" { "chest" } else { "door" };
    bake(
        &root.join(folder).join(format!("{name}.forge.json")),
        &options,
    )
}

/// Read the exact M12 artifacts from the checkout, independent of CWD.
pub fn pair(name: &str) -> Result<(Vec<u8>, Vec<u8>)> {
    let root = examples(name)?.join("game");
    let inventory: Value =
        serde_json::from_slice(&ronin_forge::read_limited(&root.join("checksums.json"))?)?;
    let read = |part: &str| -> Result<Vec<u8>> {
        let file = format!("{name}/{part}");
        let bytes = ronin_forge::read_limited(&root.join(&file)).with_context(|| file.clone())?;
        ensure!(
            inventory["algorithm"] == "blake3"
                && inventory["files"][&file] == ronin_forge::hash(&bytes),
            "E_INTEGRITY: {file}"
        );
        Ok(bytes)
    };
    Ok((read("model.glb")?, read("model.ronin.json")?))
}

pub fn runtime(name: &str) -> Result<AssetBundle> {
    let (glb, manifest) = pair(name)?;
    ronin_asset_io::load(&glb, &manifest)
}

// glTF requires an explicit alpha mode. Resolve the authoring hint before
// comparing the effective PBR parameters, including the original image bytes.
fn effective(material: &Material) -> std::borrow::Cow<'_, Material> {
    let mut result = std::borrow::Cow::Borrowed(material);
    if material.surface.alpha_mode == AlphaMode::Auto {
        result.to_mut().surface.alpha_mode = if material.base_color[3] < 1. {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        };
    }
    result
}

fn mismatch(a: &AssetBundle, b: &AssetBundle) -> Option<&'static str> {
    macro_rules! compare {
        ($($field:ident),+) => {
            // Exhaustive destructuring forces new fields into this comparison.
            let AssetBundle { materials: _, $($field),+ } = a;
            $(
                if $field != &b.$field {
                    return Some(stringify!($field));
                }
            )+
        };
    }
    compare!(
        version,
        revision,
        nodes,
        meshes,
        clips,
        skins,
        colliders,
        lods,
        diagnostics
    );
    if !a
        .materials
        .iter()
        .map(effective)
        .eq(b.materials.iter().map(effective))
    {
        return Some("materials");
    }
    None
}

/// Compare verified authoring and runtime bundles. Only the implicit alpha
/// mode may differ. Neither input is mutated or copied in its entirety.
pub fn same_content(a: &AssetBundle, b: &AssetBundle) -> bool {
    mismatch(a, b).is_none()
}

fn node(bundle: &AssetBundle, id: &str) -> Result<usize> {
    bundle
        .nodes
        .iter()
        .position(|n| n.id == id)
        .with_context(|| format!("E_REFERENCE: /nodes/{id}"))
}

fn near(actual: Vec3, expected: Vec3, label: &str) -> Result<()> {
    ensure!(
        actual.abs_diff_eq(expected, EPSILON),
        "E_FORGE: {label}: {actual} != {expected}"
    );
    Ok(())
}

fn check_hero(bundle: &AssetBundle, pose: &[ronin_asset::Node], time: f32) -> Result<Value> {
    let points = |id: &str| bundle.deformed_positions(pose, node(bundle, id)?, 0);
    let (s, c) = (time * std::f32::consts::FRAC_PI_2).sin_cos();
    let delta = 0.02 * time;
    let body = points("Body")?;
    let helmet = points("Helmet")?;
    let spare = points("Spare")?;
    ensure!(
        body.len() >= 2 && !helmet.is_empty() && !spare.is_empty(),
        "E_MESH: hero"
    );
    near(
        body[0].into(),
        Vec3::new(0.1 * c + delta * s, 1.6, -0.1 * s + delta * c),
        "morph and skin",
    )?;
    near(
        body[1].into(),
        Vec3::new(-0.05 * (1. + c), 1.35, 0.05 * s),
        "joint blend",
    )?;
    near(
        helmet[0].into(),
        Vec3::new(0.1 * c, 1.7, -0.1 * s),
        "joint attachment",
    )?;
    near(
        spare[0].into(),
        Vec3::new(0.9, 1.7, 0.),
        "unaffected instance",
    )?;
    Ok(json!({"morph_skin":body[0],"joint_blend":body[1],"helmet":helmet[0]}))
}

fn check_case(name: &str) -> Result<Value> {
    let native = native(name)?;
    let (glb, manifest) = pair(name)?;
    let loaded = ronin_asset_io::load(&glb, &manifest)?;
    let metadata: Value = serde_json::from_slice(&manifest)?;
    ensure!(metadata["profile"] == profile(name), "E_PROFILE: {name}");
    if let Some(field) = mismatch(&native, &loaded) {
        anyhow::bail!("E_FORGE: /{name}/{field}");
    }
    let bounds = native.node_bounds()?;
    ensure!(bounds == loaded.node_bounds()?, "E_FORGE: /{name}/bounds");
    ensure!(!native.revision.is_empty(), "E_FORGE: /{name}/revision");
    ensure!(!native.lods.is_empty(), "E_FORGE: /{name}/lods");
    ensure!(
        native.colliders.len() == bounds.iter().flatten().count(),
        "E_FORGE: /{name}/collider coverage"
    );

    let (anchor, expected) = match name {
        "chest" => ("lid", [0., 0.52, -0.34]),
        "door" => ("gate", [-0.45, 0., 0.]),
        "narrow" => ("gate", [-0.325, 0., 0.]),
        _ => ("Head", [0., 1.5, 0.]),
    };
    let pivot = node(&native, anchor)?;
    let clip = if name == "hero" { "turn" } else { "open" };
    ensure!(
        native.clips.len() == 1 && native.clips[0].id == clip && native.clips[0].duration() == 1.,
        "E_FORGE: /{name}/clips/{clip}"
    );
    let mut samples = vec![];
    for time in [0., 0.5, 1.] {
        let a = native.sample(0, time)?;
        let b = loaded.sample(0, time)?;
        let left = native.world_matrices(&a)?;
        let right = loaded.world_matrices(&b)?;
        ensure!(a == b && left == right, "E_FORGE: /{name}/pose/{time}");
        let world = Mat4::from_cols_array(&left[pivot]);
        near(world.transform_point3(Vec3::ZERO), expected.into(), anchor)?;
        let rotation = if name == "chest" {
            Mat4::from_rotation_x((-100_f32 * time).to_radians())
        } else {
            Mat4::from_rotation_y(time * std::f32::consts::FRAC_PI_2)
        };
        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
            near(
                world.transform_vector3(axis),
                rotation.transform_vector3(axis),
                anchor,
            )?;
        }
        let mut vertex_count = 0;
        let mut moving_center = None;
        for collider in &native.colliders {
            let i = collider.node;
            let mesh = a[i].mesh.context("E_REFERENCE: collider without mesh")?;
            let Shape::Box {
                center,
                half_extents,
            } = collider.shape
            else {
                anyhow::bail!("E_PROFILE: expected fixture box")
            };
            let local = native.meshes[mesh].bounds()?;
            near(
                Vec3::from(center) - Vec3::from(half_extents),
                local.min.into(),
                "local collider min",
            )?;
            near(
                Vec3::from(center) + Vec3::from(half_extents),
                local.max.into(),
                "local collider max",
            )?;
            if pivot == i {
                let actual = world.transform_point3(center.into());
                near(
                    actual,
                    Vec3::from(expected) + rotation.transform_vector3(center.into()),
                    "hinged collider",
                )?;
                moving_center = Some(actual.to_array());
            }
            for p in 0..native.meshes[mesh].primitives.len() {
                let points = native.deformed_positions(&a, i, p)?;
                ensure!(
                    points == loaded.deformed_positions(&b, i, p)?,
                    "E_FORGE: /{name}/nodes/{i}/primitives/{p}/positions/{time}"
                );
                vertex_count += points.len();
            }
        }
        let motion = if name == "hero" {
            check_hero(&native, &a, time)?
        } else {
            json!({"collider_center":moving_center.context("hinge missing collider")?})
        };
        samples.push(json!({"seconds":time,"vertices":vertex_count,"motion":motion}));
    }
    let passage = if matches!(name, "door" | "narrow") {
        let measure = |bundle| ronin_forge::bake::collision::corridor(bundle, 0.35, 1.8, 0.02);
        let result = measure(&native)?;
        ensure!(
            result == measure(&loaded)? && result["passes"] == (name == "door"),
            "E_FORGE: corridor {name}"
        );
        json!({"passes":result["passes"],"clear_width_m":result["clear_width_m"]})
    } else {
        Value::Null
    };
    Ok(json!({
        "ok":true,"profile":profile(name),"revision":native.revision,"glb_blake3":ronin_forge::hash(&glb),
        "manifest_blake3":ronin_forge::hash(&manifest),"nodes":native.nodes.len(),"meshes":native.meshes.len(),
        "colliders":native.colliders.len(),"lods":native.lods.len(),"anchor":anchor,"pivot":expected,
        "clip":clip,"samples":samples,"corridor":passage
    }))
}

/// Verify the native and runtime paths against each other and independent
/// fixture equations. No publication or mutation of Forge artifacts.
pub fn verify() -> Result<Value> {
    let mut cases = serde_json::Map::new();
    for name in CASES {
        cases.insert(
            name.to_owned(),
            check_case(name).with_context(|| format!("crossing Forge boundary: {name}"))?,
        );
    }
    let (door, _) = pair("door")?;
    let (_, narrow) = pair("narrow")?;
    let failure = ronin_asset_io::load(&door, &narrow)
        .err()
        .context("E_INTEGRITY: accepted another revision")?;
    ensure!(
        ronin_forge::error_code(&failure) == "E_INTEGRITY",
        "wrong failure for mismatched pair: {failure}"
    );
    Ok(json!({
        "ok":true,"schema_version":1,"asset_version":ASSET_VERSION,
        "paths":{"native":"ronin_forge::bake","runtime":"ronin_asset_io::load"},
        "cases":cases,"swapped_manifest_rejected":true,"position_tolerance_m":EPSILON
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_all_m12_pairs_and_all_three_samples() -> Result<()> {
        let report = verify()?;
        for name in CASES {
            assert_eq!(
                report["cases"][name]["samples"].as_array().unwrap().len(),
                3
            );
        }
        assert_eq!(report["cases"]["door"]["corridor"]["passes"], true);
        assert_eq!(report["cases"]["narrow"]["corridor"]["passes"], false);
        assert_eq!(report["swapped_manifest_rejected"], true);
        assert!(pair("../chest").is_err());
        assert!(native("unknown").is_err());
        Ok(())
    }
}
pub mod props;
