//! T17 compares the Forge authoring path with the checked-in runtime pairs.
//! The second coordinate system here is a mathematical oracle. Only the
//! separate C# tests exercise an installed Unity importer.
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use ronin_asset::{
    AssetBundle, Mesh, Node, Primitive,
    pbr::{Filter, Wrap},
};
use ronin_forge::bake::{BakeProfile, bake, prepare};
use std::{fs, path::Path};

const METRES: f32 = 1e-5;
const DIRECTION: f32 = 1e-4;
const TIMES: [f32; 5] = [0., 0.25, 0.5, 0.75, 1.];

fn pair(name: &str) -> Result<(AssetBundle, AssetBundle)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let game = root.join("game").join(name);
    let runtime = ronin_asset_io::load(
        &fs::read(game.join("model.glb"))?,
        &fs::read(game.join("model.ronin.json"))?,
    )?;
    let authored = if name == "hero" {
        let temp = tempfile::tempdir()?;
        let file = temp.path().join("hero.glb");
        fs::write(&file, &ronin_fixtures::generate()?["hero.glb"])?;
        bake(&file, &BakeProfile::named("game-character")?)?
    } else {
        let source = root
            .join(if name == "chest" { "chest" } else { "door" })
            .join(format!("{name}.forge.json"));
        bake(&source, &BakeProfile::named("game-static")?)?
    };
    Ok((authored, runtime))
}
fn index(nodes: &[Node], name: &str) -> usize {
    nodes
        .iter()
        .position(|n| n.id == name)
        .unwrap_or_else(|| panic!("missing {name}"))
}
fn near(actual: Vec3, expected: Vec3, limit: f32) {
    assert!(
        actual.distance(expected) <= limit,
        "{actual} vs {expected}, tolerance {limit}"
    );
}
fn flip(v: Vec3) -> Vec3 {
    Vec3::new(-v.x, v.y, v.z)
}

// Build the hierarchy again from converted local TRS. This side never reads
// a Ronin world matrix. Basis changes commute with parent-child composition.
fn reflected_world(nodes: &[Node], i: usize) -> Mat4 {
    let mut result = Mat4::IDENTITY;
    let mut current = Some(i);
    while let Some(index) = current {
        let node = &nodes[index];
        let [x, y, z, w] = node.rotation;
        let local = Mat4::from_scale_rotation_translation(
            Vec3::from_array(node.scale),
            Quat::from_xyzw(x, -y, -z, w).normalize(),
            flip(Vec3::from_array(node.translation)),
        );
        result = local * result;
        current = node.parent;
    }
    result
}
fn compare_trs(world: Mat4, reflected: Mat4) {
    near(
        reflected.transform_point3(Vec3::ZERO),
        flip(world.transform_point3(Vec3::ZERO)),
        METRES,
    );
    let unscaled = world.inverse().transpose();
    let unscaled_reflected = reflected.inverse().transpose();
    for direction in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::new(-2., -1., 2.) / 3.] {
        let expected = world.transform_vector3(direction);
        let actual = reflected.transform_vector3(flip(direction));
        near(actual, flip(expected), METRES);
        assert!((actual.length() - expected.length()).abs() <= 1e-5 * expected.length());
        near(
            unscaled_reflected
                .transform_vector3(flip(direction))
                .normalize(),
            flip(unscaled.transform_vector3(direction).normalize()),
            DIRECTION,
        );
    }
}

#[test]
fn authored_and_runtime_coordinates_agree_for_every_instance_and_pose() -> Result<()> {
    for name in ["chest", "door", "narrow", "hero"] {
        let (a, b) = pair(name)?;
        assert_eq!(a.revision, b.revision, "{name}");
        assert_eq!(a.nodes, b.nodes, "{name}");
        assert_eq!(a.materials, b.materials, "{name}");
        assert_eq!(a.meshes, b.meshes, "{name}");
        assert_eq!(a.clips, b.clips, "{name}");
        assert_eq!(a.skins, b.skins, "{name}");
        assert_eq!(a.lods, b.lods, "{name}");
        assert_eq!(a.colliders, b.colliders, "{name}");
        assert_eq!(a.node_bounds()?, b.node_bounds()?);
        assert_eq!(b.clips.len(), 1);
        assert_eq!(b.clips[0].duration(), 1.);
        for t in TIMES {
            let authored = a.sample(0, t)?;
            let loaded = b.sample(0, t)?;
            let worlds = a.world_matrices(&authored)?;
            let runtime = b.world_matrices(&loaded)?;
            for (i, n) in authored.iter().enumerate() {
                let j = index(&loaded, &n.id);
                assert_eq!(worlds[i], runtime[j], "{} at t={t}", n.id);
                let world = Mat4::from_cols_array(&worlds[i]);
                let converted = reflected_world(&loaded, j);
                compare_trs(world, converted);
                let Some(mesh) = n.mesh else { continue };
                for (k, primitive) in a.meshes[mesh].primitives.iter().enumerate() {
                    let original = a.deformed_positions(&authored, i, k)?;
                    let reloaded = b.deformed_positions(&loaded, j, k)?;
                    assert_eq!(original.len(), reloaded.len());
                    for (vertex, (p, q)) in original.iter().zip(&reloaded).enumerate() {
                        let expected = Vec3::from_array(*p);
                        near(Vec3::from_array(*q), expected, METRES);
                        if n.skin.is_none() && primitive.morphs.is_empty() {
                            let local = Vec3::from_array(primitive.positions[vertex]);
                            near(
                                converted.transform_point3(flip(local)),
                                flip(expected),
                                METRES,
                            );
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn signed_opening_angles_and_hinges_follow_the_metric_recipes() -> Result<()> {
    for name in ["door", "narrow", "chest"] {
        let (_, scene) = pair(name)?;
        let iron = scene.materials.iter().find(|m| m.id == "iron").unwrap();
        assert_eq!(iron.base_color, [0.078, 0.09, 0.115, 1.]);
        assert_eq!((iron.metallic, iron.roughness), (0.9, 0.35));
        for t in TIMES {
            let pose = scene.sample(0, t)?;
            let matrices = scene.world_matrices(&pose)?;
            let transform = |id| Mat4::from_cols_array(&matrices[index(&pose, id)]);
            if name == "chest" {
                let hinge = Vec3::new(0., 0.52, -0.34);
                let (s, c) = (-100f32.to_radians() * t).sin_cos();
                near(transform("lid").transform_point3(Vec3::ZERO), hinge, METRES);
                near(
                    transform("lid").transform_vector3(Vec3::Z),
                    Vec3::new(0., -s, c),
                    DIRECTION,
                );
                near(
                    transform("catch").transform_point3(Vec3::ZERO),
                    hinge + Vec3::new(0., 0.04 * c - 0.718 * s, 0.04 * s + 0.718 * c),
                    METRES,
                );
            } else {
                let width = if name == "door" { 0.90 } else { 0.65 };
                let hinge = Vec3::new(-0.5 * width, 0., 0.);
                let (s, c) = (std::f32::consts::FRAC_PI_2 * t).sin_cos();
                let gate = transform("gate");
                near(gate.transform_point3(Vec3::ZERO), hinge, METRES);
                near(
                    gate.transform_point3(Vec3::X * width),
                    hinge + Vec3::new(width * c, 0., -width * s),
                    METRES,
                );
                let bounds = scene.meshes[pose[index(&pose, "gate")].mesh.unwrap()].bounds()?;
                near(
                    Vec3::from_array(bounds.max) - Vec3::from_array(bounds.min),
                    Vec3::new(width, 2.27, 0.04),
                    METRES,
                );
            }
        }
    }
    Ok(())
}

#[test]
fn asymmetric_corners_skinning_and_morph_have_analytic_answers() -> Result<()> {
    let (authored, runtime) = pair("hero")?;
    let colours = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0]];
    for scene in [&authored, &runtime] {
        let body = index(&scene.nodes, "Body");
        let helmet = index(&scene.nodes, "Helmet");
        let spare = index(&scene.nodes, "Spare");
        assert_eq!(scene.nodes[helmet].mesh, scene.nodes[spare].mesh);
        let shell = &scene.meshes[scene.nodes[helmet].mesh.unwrap()].primitives[0];
        assert_eq!(&shell.uvs[..4], &[[1., 1.], [0., 1.], [0., 0.], [1., 0.]]);
        let material = &scene.materials[shell.material.unwrap()];
        assert_eq!(material.id, "Corners");
        assert_eq!(
            (material.base_color, material.metallic, material.roughness),
            ([1.; 4], 0., 0.7)
        );
        let slot = material.surface.base_color_texture.as_ref().unwrap();
        assert_eq!(slot.tex_coord, 0);
        assert_eq!(
            (slot.sampler.wrap_s, slot.sampler.wrap_t),
            (Wrap::Repeat, Wrap::Repeat)
        );
        assert_eq!(
            (slot.sampler.min_filter, slot.sampler.mag_filter),
            (Some(Filter::Nearest), Some(Filter::Nearest))
        );
        assert_eq!(slot.image.mime_type, "image/png");
        let pixels = image::load_from_memory(&slot.image.bytes)?.to_rgb8();
        assert_eq!(pixels.dimensions(), (2, 2));
        for (i, expected) in colours.iter().enumerate() {
            let x = (i % 2) as u32;
            let y = (i / 2) as u32;
            let uv = Vec2::new(0.25 + 0.5 * x as f32, 0.25 + 0.5 * y as f32);
            let converted = convert_uv(uv);
            assert_eq!(pixels.get_pixel(x, y).0, *expected);
            assert_eq!(
                pixels
                    .get_pixel((2. * converted.x) as u32, 1 - (2. * converted.y) as u32)
                    .0,
                *expected
            );
            assert_ne!(pixels.get_pixel(x, 1 - y).0, *expected);
        }
        for t in TIMES {
            let pose = scene.sample(0, t)?;
            let (s, c) = (std::f32::consts::FRAC_PI_2 * t).sin_cos();
            let vertex = |i, j| -> Result<Vec3> {
                Ok(Vec3::from_array(scene.deformed_positions(&pose, i, 0)?[j]))
            };
            near(
                vertex(helmet, 0)?,
                Vec3::new(0.1 * c, 1.7, -0.1 * s),
                METRES,
            );
            near(vertex(spare, 0)?, Vec3::new(0.9, 1.7, 0.), METRES);
            let delta = 0.02 * t;
            let face = Vec3::new(0.1 * c + delta * s, 1.6, -0.1 * s + delta * c);
            near(vertex(body, 0)?, face, METRES);
            near(
                vertex(body, 1)?,
                Vec3::new(-0.05 * (1. + c), 1.35, 0.05 * s),
                METRES,
            );

            // The first vertex is fully bound to Head. Reconstruct it in the
            // reflected basis from the rest vertex, morph and inverse bind.
            let mesh = &scene.meshes[scene.nodes[body].mesh.unwrap()].primitives[0];
            let skin = &scene.skins[scene.nodes[body].skin.unwrap()];
            let joint = usize::from(mesh.influences[0].joints[0][0]);
            let h = Mat4::from_scale(Vec3::new(-1., 1., 1.));
            let bind = h * Mat4::from_cols_array(&skin.inverse_bind_matrices[joint]) * h;
            let palette = reflected_world(&pose, skin.joints[joint]) * bind;
            let original = Vec3::from_array(mesh.positions[0]);
            let morph = Vec3::from_array(mesh.morphs[0].positions[0]);
            near(
                palette.transform_point3(flip(original) + pose[body].weights[0] * flip(morph)),
                flip(face),
                METRES,
            );
        }
    }
    Ok(())
}

fn convert_uv(uv: Vec2) -> Vec2 {
    Vec2::new(uv.x, 1. - uv.y)
}

#[derive(Clone, Copy)]
struct Triangle {
    p: [Vec3; 3],
    n: [Vec3; 3],
    tangent: [Vec4; 3],
    uv: [Vec2; 3],
}
impl Triangle {
    fn read(p: &Primitive, face: [u32; 3]) -> Self {
        let ids = face.map(|i| i as usize);
        Self {
            p: ids.map(|i| Vec3::from_array(p.positions[i])),
            n: ids.map(|i| Vec3::from_array(p.normals[i])),
            tangent: ids.map(|i| Vec4::from_array(p.tangents[i])),
            uv: ids.map(|i| Vec2::from_array(p.uvs[i])),
        }
    }
    fn transformed(self, world: Mat4) -> Self {
        let inv_t = world.inverse().transpose();
        Self {
            p: self.p.map(|p| world.transform_point3(p)),
            n: self.n.map(|n| inv_t.transform_vector3(n).normalize()),
            tangent: self.tangent.map(|t| {
                world
                    .transform_vector3(t.truncate())
                    .normalize()
                    .extend(t.w)
            }),
            uv: self.uv,
        }
    }
    fn reversed(mut self) -> Self {
        self.p.swap(1, 2);
        self.n.swap(1, 2);
        self.uv.swap(1, 2);
        self.tangent.swap(1, 2);
        self
    }
    fn reflected(self) -> Self {
        Self {
            p: self.p.map(flip),
            n: self.n.map(flip),
            tangent: self.tangent.map(|t| flip(t.truncate()).extend(t.w)),
            uv: self.uv.map(convert_uv),
        }
        .reversed()
    }

    // Independent of the stored normals and tangents. Solve for dP/du and
    // dP/dv on the triangle, including the sign of the UV determinant.
    fn verify_frame(&self) -> Result<()> {
        let [a, b, c] = self.p;
        let [u, v, w] = self.uv;
        let (e, f) = (b - a, c - a);
        let (s, t) = (v - u, w - u);
        let det = s.perp_dot(t);
        ensure!(det.abs() > 1e-9, "degenerate UVs");
        let normal = e.cross(f).try_normalize().context("degenerate geometry")?;
        let du = ((e * t.y - f * s.y) / det).normalize();
        let dv = (f * s.x - e * t.x) / det;
        for i in 0..3 {
            let tangent = self.tangent[i];
            ensure!(self.n[i].distance(normal) <= DIRECTION, "normal or winding");
            ensure!(
                tangent.truncate().distance(du) <= DIRECTION,
                "tangent direction"
            );
            ensure!(
                tangent.w.abs() == 1. && normal.cross(du).dot(dv) * tangent.w > 0.,
                "tangent handedness"
            );
        }
        Ok(())
    }
    // A second reflection can still yield a perfectly valid triangle. Use
    // known asymmetric landmarks to verify the source-to-target mapping too.
    fn verify_conversion(&self, target: &Self) -> Result<()> {
        target.verify_frame()?;
        for (src, dst) in [(0, 0), (1, 2), (2, 1)] {
            let [x, y, z] = self.p[src].to_array();
            ensure!(
                target.p[dst].distance(Vec3::new(-x, y, z)) <= METRES,
                "unexpected axis conversion count"
            );
            let uv = self.uv[src];
            ensure!(
                target.uv[dst].distance(Vec2::new(uv.x, 1. - uv.y)) < 1e-6,
                "UV orientation"
            );
        }
        Ok(())
    }
}

#[test]
fn every_rigid_face_matches_winding_and_uv_derivatives() -> Result<()> {
    for name in ["chest", "door", "narrow"] {
        let (authored, runtime) = pair(name)?;
        for scene in [authored, runtime] {
            let mut count = 0;
            for mesh in &scene.meshes {
                for p in &mesh.primitives {
                    assert_eq!(p.tangents.len(), p.positions.len());
                    assert_eq!(p.normals.len(), p.positions.len());
                    assert_eq!(p.uvs.len(), p.positions.len());
                    let (faces, rest) = p.indices.as_chunks::<3>();
                    assert!(rest.is_empty() && !faces.is_empty());
                    for &ids in faces {
                        let face = Triangle::read(p, ids);
                        face.verify_frame()
                            .with_context(|| format!("{name} {} {ids:?}", mesh.id))?;
                        face.verify_conversion(&face.reflected())
                            .with_context(|| format!("reflected {name} {} {ids:?}", mesh.id))?;
                        count += 1;
                    }
                }
            }
            assert!(count > 0);
        }
    }
    Ok(())
}

fn oblique(sign: f32) -> Result<(AssetBundle, AssetBundle)> {
    let origin = Vec3::new(0.25, -0.5, 1.);
    let tangent = Vec3::new(1., 2., 2.) / 3.;
    let bitangent = Vec3::new(-2., 2., -1.) / 3.;
    let normal = Vec3::new(-2., -1., 2.) / 3.;
    let uv = if sign > 0. {
        vec![[0.25, 0.25], [0.75, 0.25], [0.25, 0.75]]
    } else {
        vec![[0.25, 0.75], [0.75, 0.75], [0.25, 0.25]]
    };
    let data = AssetBundle {
        revision: format!("oblique-{sign}"),
        nodes: vec![Node {
            id: "probe".into(),
            mesh: Some(0),
            translation: [1., 2., -3.],
            rotation: [0.5; 4],
            scale: [2., 0.5, 1.25],
            ..Default::default()
        }],
        meshes: vec![Mesh {
            id: "sail".into(),
            primitives: vec![Primitive {
                positions: vec![
                    origin.to_array(),
                    (origin + 1.5 * tangent).to_array(),
                    (origin + 0.75 * bitangent).to_array(),
                ],
                normals: vec![normal.to_array(); 3],
                tangents: vec![tangent.extend(sign).to_array(); 3],
                indices: vec![0, 1, 2],
                uvs: uv,
                ..Default::default()
            }],
        }],
        ..Default::default()
    };
    let (authored, _) = prepare(data, &BakeProfile::named("game-static")?)?;
    let glb = ronin_gltf::encode(&authored)?;
    let sidecar = ronin_asset_io::encode_manifest(&authored, "game-static", &glb)?;
    let runtime = ronin_asset_io::load(&glb, &sidecar)?;
    Ok((authored, runtime))
}

#[test]
fn oblique_nonuniform_scale_rejects_double_conversion_and_wrong_frames() -> Result<()> {
    for sign in [-1., 1.] {
        let (a, b) = oblique(sign)?;
        assert_eq!(a, b);
        let world = Mat4::from_cols_array(&a.world_matrices(&a.nodes)?[0]);
        let target = reflected_world(&b.nodes, 0);
        compare_trs(world, target);
        let tri = Triangle::read(&a.meshes[0].primitives[0], [0, 1, 2]);
        let actual = Triangle::read(&b.meshes[0].primitives[0], [0, 1, 2]);
        let source = tri.transformed(world);
        near(source.p[0], Vec3::new(2.25, 2.5, -3.25), METRES);
        source.verify_frame()?;
        let converted = actual.reflected().transformed(target);
        source.verify_conversion(&converted)?;
        let twice = converted.reflected();
        twice.verify_frame()?;
        assert_eq!(
            source.verify_conversion(&twice).unwrap_err().to_string(),
            "unexpected axis conversion count"
        );
        assert!(source.verify_conversion(&converted.reversed()).is_err());

        let mut wrong = converted;
        wrong.n = actual
            .reversed()
            .n
            .map(|n| target.transform_vector3(flip(n)).normalize());
        assert_eq!(
            wrong.verify_frame().unwrap_err().to_string(),
            "normal or winding"
        );
        let mut wrong = converted;
        wrong.tangent = wrong.tangent.map(|t| t.truncate().extend(-t.w));
        assert_eq!(
            wrong.verify_frame().unwrap_err().to_string(),
            "tangent handedness"
        );
        let mut wrong = converted;
        wrong.uv = wrong.uv.map(convert_uv);
        assert!(source.verify_conversion(&wrong).is_err());

        // Probe the alternative hypothesis of reflecting only tangent Z.
        let mut wrong = actual.reflected();
        wrong.tangent = actual
            .reversed()
            .tangent
            .map(|v| Vec4::new(v.x, v.y, -v.z, v.w));
        assert_eq!(
            wrong.verify_frame().unwrap_err().to_string(),
            "tangent direction"
        );
    }
    Ok(())
}
