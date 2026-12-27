//! T15. Local synthetic corpus and deterministic mutations. All files live
//! under per-test temporary directories, including interrupted publications.
use anyhow::{Context, Result};
use gltf::binary::Glb;
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use ronin_asset_io::{decode, encode_manifest, load};
use ronin_forge::{
    ForgeDocument, Project, SourceAsset, apply,
    edit::{EditBatch, Operation},
    error_code, export, import, plan,
    storage::{StageDir, publish},
    with_cancellation, write_lock,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::Command,
    sync::{Arc, Barrier, atomic::AtomicBool},
    thread,
    time::{Duration, Instant},
};

fn hero() -> Result<Vec<u8>> {
    ronin_fixtures::generate()?
        .remove("hero.glb")
        .context("missing synthetic character")
}
fn rewrite(bytes: &[u8], edit: impl FnOnce(&mut Value, &mut Vec<u8>)) -> Result<Vec<u8>> {
    let mut glb = Glb::from_slice(bytes)?;
    let mut json = serde_json::from_slice(&glb.json)?;
    edit(&mut json, glb.bin.as_mut().unwrap().to_mut());
    glb.json = serde_json::to_vec(&json)?.into();
    Ok(glb.to_vec()?)
}
fn batch(revision: &str) -> EditBatch {
    EditBatch {
        schema_version: 1,
        expected_revision: revision.into(),
        policy: "strict".into(),
        operations: vec![Operation::scale_local("Helmet", [1.15; 3])],
    }
}
fn rejected<T>(result: Result<T>, code: &str) {
    let error = result.err().expect("expected rejection");
    assert_eq!(error_code(&error), code, "{error:#}");
}
fn reject_import(bytes: &[u8], code: &str, runtime: &str) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("source.glb");
    let dest = dir.path().join("result.forge.json");
    fs::write(&src, bytes)?;
    rejected(import(&src, &dest), code);
    rejected(decode(bytes), runtime);
    assert_eq!(fs::read(&src)?, bytes);
    assert_eq!(fs::read_dir(dir.path())?.count(), 1);
    Ok(())
}

fn distribution(bytes: &[u8]) -> Result<(ronin_asset::AssetBundle, Vec<u8>)> {
    let mut bundle = decode(bytes)?;
    bundle.lods = bundle
        .meshes
        .iter()
        .enumerate()
        .map(|(mesh, m)| ronin_asset::Level {
            mesh,
            level: 0,
            ratio: 1.,
            triangles: m.triangles(),
            geometry: None,
        })
        .collect();
    let sidecar = encode_manifest(&bundle, "game-character", bytes)?;
    assert_eq!(load(bytes, &sidecar)?, bundle);
    Ok((bundle, sidecar))
}

#[test]
fn complete_prefix_sweep_and_chunk_lengths() -> Result<()> {
    let good = hero()?;
    let (_, sidecar) = distribution(&good)?;
    for n in 0..good.len() {
        assert!(
            SourceAsset::parse(&good[..n]).is_err(),
            "authoring prefix {n}"
        );
        assert!(decode(&good[..n]).is_err(), "runtime prefix {n}");
        rejected(load(&good[..n], &sidecar), "E_INTEGRITY");
    }
    for n in 0..sidecar.len() {
        rejected(load(&good, &sidecar[..n]), "E_CONTRACT");
    }
    let first_bin = 20 + ronin_gltf::split(&good)?.json.len();
    for i in [12, first_bin] {
        let mut broken = good.clone();
        broken[i..i + 4].copy_from_slice(&(u32::MAX - 3).to_le_bytes());
        reject_import(&broken, "E_CHUNK", "E_GLB")?;
    }
    reject_import(&good[..good.len() - 1], "E_HEADER", "E_GLB")
}

fn hierarchy(bytes: &[u8], depth: usize) -> Result<Vec<u8>> {
    rewrite(bytes, |doc, _| {
        let nodes = doc["nodes"].as_array_mut().unwrap();
        let first = nodes.len();
        for i in first..first + depth {
            let mut node = json!({"name":format!("chain-{i}")});
            if i + 1 < first + depth {
                node["children"] = json!([i + 1]);
            }
            nodes.push(node);
        }
        doc["scenes"][0]["nodes"]
            .as_array_mut()
            .unwrap()
            .push(json!(first));
    })
}

#[test]
fn hierarchy_and_json_nesting_have_separate_limits() -> Result<()> {
    let bytes = hero()?;
    let limit = hierarchy(&bytes, 256)?;
    SourceAsset::parse(&limit[..])?.inspect()?;
    decode(&limit)?;
    for depth in [257, 4096] {
        reject_import(&hierarchy(&bytes, depth)?, "E_LIMIT", "E_LIMIT")?;
    }
    let mut glb = Glb::from_slice(&bytes)?;
    let mut json = br#"{"asset":{"version":"2.0"},"extras":"#.to_vec();
    json.extend([b'['; 4096]);
    json.extend([b']'; 4096]);
    json.push(b'}');
    let e = ronin_gltf::parse_json(&json).unwrap_err();
    assert!(e.to_string().contains("recursion limit"), "{e}");
    glb.json = json.into();
    reject_import(&glb.to_vec()?, "E_INVALID_SOURCE", "E_PROFILE")
}

fn wide_png(bytes: &[u8], width: u32) -> Result<Vec<u8>> {
    // Valid CRC, actual rows, and a small height. The test only exceeds one
    // dimension and does not require allocating an oversized pixel buffer.
    let mut png = vec![];
    PngEncoder::new(&mut png).write_image(
        &vec![1; width as usize * 3],
        width,
        1,
        ExtendedColorType::Rgb8,
    )?;
    rewrite(bytes, |doc, bin| {
        let index = doc["images"][0]["bufferView"].as_u64().unwrap() as usize;
        doc["bufferViews"][index] =
            json!({"buffer":0,"byteOffset":bin.len(),"byteLength":png.len()});
        bin.extend(png);
        doc["buffers"][0]["byteLength"] = json!(bin.len());
    })
}

#[test]
fn png_dimensions_and_implicit_external_references() -> Result<()> {
    let bytes = hero()?;
    let limit = wide_png(&bytes, 8192)?;
    SourceAsset::parse(&limit[..])?;
    decode(&limit)?;
    reject_import(&wide_png(&bytes, 8193)?, "E_LIMIT", "E_LIMIT")?;
    for table in ["buffers", "images"] {
        let linked = rewrite(&bytes, |d, _| {
            d[table][0]["uri"] = json!("../fora da raiz.bin");
            if table == "images" {
                d[table][0].as_object_mut().unwrap().remove("bufferView");
            }
        })?;
        reject_import(&linked, "E_EXTERNAL_UNSUPPORTED", "E_PROFILE")?;
    }
    let path = tempfile::tempdir()?;
    let src = path.path().join("large.glb");
    fs::File::create(&src)?.set_len(ronin_gltf::MAX_BYTES as u64 + 1)?;
    rejected(
        import(&src, &path.path().join("refused.forge.json")),
        "E_LIMIT",
    );
    assert_eq!(fs::read_dir(path.path())?.count(), 1);
    Ok(())
}

// Reproducible on all target word sizes. The generator only selects inputs.
struct Cases(u32);
impl Cases {
    fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
    fn mutate(&mut self, source: &[u8]) -> Vec<u8> {
        let mut bytes = source.to_vec();
        for _ in 0..=self.next() % 4 {
            let i = self.next() as usize % bytes.len();
            bytes[i] ^= 1 << (self.next() % 8);
        }
        bytes
    }
}

#[test]
fn deterministic_local_reader_fuzz() -> Result<()> {
    let bytes = hero()?;
    let source = SourceAsset::parse(&bytes[..])?;
    let project = serde_json::to_vec(&ForgeDocument::new(source.hash(), source.json())?)?;
    let raw = ronin_gltf::split(&bytes)?;
    let (bundle, sidecar) = distribution(&bytes)?;
    let mut rng = Cases(0x524f4e49);
    let mut valid = 0;
    let mut invalid = 0;
    for _ in 0..512 {
        let random = (0..rng.next() % 4096)
            .map(|_| rng.next() as u8)
            .collect::<Vec<_>>();
        for input in [&random, &rng.mutate(&bytes)] {
            if let Ok(asset) = SourceAsset::parse(&input[..]) {
                assert_eq!(asset.bytes(), input);
                assert_eq!(asset.hash(), ronin_forge::hash(input));
                let _ = asset.inspect();
            }
            match decode(input) {
                Ok(bundle) => {
                    bundle.validate()?;
                    valid += 1;
                }
                Err(e) => {
                    assert!(!e.to_string().is_empty());
                    invalid += 1;
                }
            }
        }
        if let Ok(reloaded) = load(&bytes, &rng.mutate(&sidecar)) {
            // A mutation can cancel an earlier bit flip. Never accept a
            // changed distribution under the original integrity digest.
            assert_eq!(reloaded, bundle);
        }
        for doc in [random, rng.mutate(raw.json), rng.mutate(&project)] {
            if let Ok(parsed) = ronin_gltf::parse_json(&doc) {
                assert_eq!(
                    ronin_gltf::parse_json(&serde_json::to_vec(&parsed)?)?,
                    parsed
                );
            }
            if let Ok(migrated) = ForgeDocument::decode(&doc) {
                assert_eq!(
                    ForgeDocument::decode(&serde_json::to_vec(&migrated)?)?,
                    migrated
                );
            }
            assert!(load(&bytes, &doc).is_err());
        }
    }
    assert!(
        valid > 0 && invalid >= 512,
        "valid {valid}, invalid {invalid}"
    );
    Ok(())
}

fn create_project(root: &Path) -> Result<std::path::PathBuf> {
    let input = root.join("sintético.glb");
    let project = root.join("herói.forge.json");
    fs::write(&input, hero()?)?;
    import(&input, &project)?;
    Ok(project)
}

#[test]
fn old_project_migrates_on_edit_and_future_project_is_refused() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let path = create_project(root)?;
    let imported = Project::open(&path)?.document;
    let stored = root.join(&imported.source_path);
    let raw = fs::read(&stored)?;
    let old = serde_json::to_vec(&json!({
        "schema_version":0,"source_hash":imported.source_hash,
        "source_path":imported.source_path,"ids":imported.ids
    }))?;
    fs::write(&path, &old)?;
    assert_eq!(Project::open(&path)?.document, imported);
    let copy = root.join("exact.glb");
    export(&path, "exact", &copy)?;
    assert_eq!(fs::read(&copy)?, raw);
    let request = batch(&imported.revision);
    let preview = plan(&path, &request)?;
    assert_eq!(fs::read(&path)?, old);
    let result = apply(&path, &request)?;
    assert_eq!(result["revision"], preview["proposed_revision"]);
    let migrated = Project::open(&path)?;
    let mut current: Value = serde_json::from_slice(&fs::read(&path)?)?;
    assert_eq!(current["schema_version"], 1);
    assert_eq!(migrated.document.generation, 1);
    assert_eq!(migrated.document.ids, imported.ids);
    assert_eq!(
        migrated.document.parent_revision.as_deref(),
        Some(imported.revision.as_str())
    );
    let strict = root.join("strict.glb");
    export(&path, "strict", &strict)?;
    assert_eq!(fs::read(strict)?, migrated.edited_bytes()?);
    current["schema_version"] = json!(2);
    let future = serde_json::to_vec(&current)?;
    fs::write(&path, &future)?;
    let denied = root.join("denied.glb");
    let next = batch(&migrated.document.revision);
    rejected(Project::open(&path), "E_VERSION");
    rejected(plan(&path, &next), "E_VERSION");
    rejected(apply(&path, &next), "E_VERSION");
    rejected(export(&path, "strict", &denied), "E_VERSION");
    assert!(!denied.exists());
    assert_eq!(fs::read(&path)?, future);
    assert_eq!(fs::read(&stored)?, raw);
    Ok(())
}

#[test]
fn interrupted_writer_releases_lock_and_unpublished_files_stay_invisible() -> Result<()> {
    const CHILD: &str = "RONIN_M11_INTERRUPTION_PROJECT";
    if let Some(manifest) = std::env::var_os(CHILD) {
        // Exit without running destructors after persisting the old checkpoint.
        // This child consumes only the synthetic project made by its parent.
        let path = Path::new(&manifest);
        let root = path.parent().unwrap();
        let project = Project::open(path)?;
        assert_eq!(project.source.bytes(), hero()?);
        let lock = fs::File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(root.join(".forge/write.lock"))?;
        write_lock(&lock)?;
        let snapshot = root
            .join(".forge/revisions")
            .join(format!("{}.forge.json", project.document.revision));
        publish(&snapshot, &fs::read(path)?, false)?;
        let stage = StageDir::new(&root.join("release"))?;
        publish(&stage.path().join("incomplete"), b"{", false)?;
        std::process::exit(73);
    }
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let path = create_project(root)?;
    let before = fs::read(&path)?;
    let initial = Project::open(&path)?.document;
    let status = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "interrupted_writer_releases_lock_and_unpublished_files_stay_invisible",
        ])
        .env(CHILD, &path)
        .status()?;
    assert_eq!(status.code(), Some(73));
    let out = root.join("release");
    assert!(!out.exists());
    assert!(fs::read_dir(root)?.flatten().any(|e| {
        e.file_name().to_string_lossy().starts_with(".ronin-stage-")
            && e.path().join("incomplete").is_file()
    }));
    assert_eq!(fs::read(&path)?, before);
    assert_eq!(Project::open(&path)?.document, initial);
    let request = batch(&initial.revision);
    let result = with_cancellation(
        Arc::new(AtomicBool::new(false)),
        Instant::now() + Duration::from_secs(15),
        || apply(&path, &request),
    )?;
    assert_eq!(result["published"], true);
    let recovered = Project::open(&path)?;
    assert_eq!(recovered.document.generation, 1);
    let stage = StageDir::new(&out)?;
    export(&path, "strict", &stage.path().join("model.glb"))?;
    stage.commit()?;
    assert_eq!(fs::read(out.join("model.glb"))?, recovered.edited_bytes()?);
    assert!(!out.join("incomplete").exists());
    assert_eq!(fs::read(root.join(&initial.source_path))?, hero()?);
    Ok(())
}

#[test]
fn concurrent_same_revision_edits_only_publish_once() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = create_project(temp.path())?;
    let initial = Project::open(&path)?.document;
    let request = batch(&initial.revision);
    let ready = Barrier::new(2);
    let mut results = thread::scope(|scope| {
        let writer = || {
            ready.wait();
            with_cancellation(
                Arc::new(AtomicBool::new(false)),
                Instant::now() + Duration::from_secs(15),
                || apply(&path, &request),
            )
        };
        let a = scope.spawn(writer);
        let b = scope.spawn(writer);
        [a.join().unwrap(), b.join().unwrap()]
    });
    if results[0].is_err() {
        results.swap(0, 1);
    }
    let [winner, stale] = results;
    let edited = Project::open(&path)?;
    assert_eq!(winner?["revision"], edited.document.revision);
    rejected(stale, "E_REVISION_CONFLICT");
    assert_eq!(edited.document.generation, 1);
    assert_eq!(edited.document.operations.len(), 1);
    assert_eq!(edited.source.bytes(), hero()?);
    Ok(())
}

// These are isolated preservation probes. No codec or extension semantics are
// implied by successfully copying a GLB containing an opaque marker.
const EXTENSIONS: &[(&str, &str)] = &[
    ("KHR_draco_mesh_compression", "/meshes/0/primitives/0"),
    ("EXT_meshopt_compression", "/bufferViews/0"),
    ("KHR_meshopt_compression", "/bufferViews/0"),
    ("KHR_mesh_quantization", ""),
    ("KHR_texture_basisu", "/textures/0"),
    ("EXT_texture_webp", "/textures/0"),
    ("EXT_texture_avif", "/textures/0"),
    ("MSFT_texture_dds", "/textures/0"),
    (
        "KHR_texture_transform",
        "/materials/0/pbrMetallicRoughness/baseColorTexture",
    ),
    ("KHR_materials_unlit", "/materials/0"),
    ("KHR_materials_clearcoat", "/materials/0"),
    ("KHR_materials_emissive_strength", "/materials/0"),
    ("KHR_materials_ior", "/materials/0"),
    ("KHR_materials_sheen", "/materials/0"),
    ("KHR_materials_specular", "/materials/0"),
    ("KHR_materials_transmission", "/materials/0"),
    ("KHR_materials_volume", "/materials/0"),
    ("KHR_materials_variants", "/meshes/0/primitives/0"),
    ("KHR_lights_punctual", "/nodes/0"),
    ("EXT_mesh_gpu_instancing", "/nodes/4"),
    ("MSFT_lod", "/nodes/4"),
    ("KHR_animation_pointer", "/animations/0/channels/0/target"),
    ("RONIN_unknown", "/nodes/3"),
];

fn extension_case(good: &[u8], name: &str, pointer: &str, required: bool) -> Result<()> {
    let bytes = rewrite(good, |doc, _| {
        doc["extensionsUsed"] = json!([name]);
        if required {
            doc["extensionsRequired"] = json!([name]);
        }
        if !pointer.is_empty() {
            doc.pointer_mut(pointer).unwrap()["extensions"][name] = json!({"opaque":[1,2,3]});
        }
    })?;
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("src.glb");
    let path = dir.path().join("project.forge.json");
    let copy = dir.path().join("exact.glb");
    fs::write(&src, &bytes)?;
    import(&src, &path)?;
    let before = fs::read(&path)?;
    let project = Project::open(&path)?;
    let view = project.inspect()?;
    if required {
        assert_eq!(view["exact_only"], true, "{name}");
        assert_eq!(view["extensions_required"], json!([name]));
        assert_eq!(view["nodes"], json!([]));
    } else {
        assert_eq!(view["opaque_extensions"], true, "{name}");
        assert_eq!(view["extensions_used"], json!([name]));
        assert_eq!(view["nodes"][3]["reason"], "E_UNSUPPORTED_EXTENSION");
    }
    export(&path, "exact", &copy)?;
    assert_eq!(fs::read(copy)?, bytes, "{name}");
    let request = batch(&project.document.revision);
    rejected(plan(&path, &request), "E_UNSUPPORTED_EXTENSION");
    rejected(apply(&path, &request), "E_UNSUPPORTED_EXTENSION");
    rejected(decode(&bytes), "E_PROFILE");
    assert_eq!(fs::read(&path)?, before, "{name}");
    assert_eq!(fs::read(&src)?, bytes, "{name}");
    Ok(())
}

#[test]
fn each_extension_is_opaque_with_or_without_a_core_fallback() -> Result<()> {
    let bytes = hero()?;
    let matrix = include_str!("../../../docs/format-matrix.md");
    for &(name, ptr) in EXTENSIONS {
        assert!(
            matrix.contains(&format!("`{name}`")),
            "missing matrix entry {name}"
        );
        for required in [false, true] {
            extension_case(&bytes, name, ptr, required)
                .with_context(|| format!("{name} required={required}"))?;
        }
    }
    let undeclared = rewrite(&bytes, |doc, _| {
        doc["extensionsRequired"] = json!(["RONIN_unknown"])
    })?;
    reject_import(&undeclared, "E_EXTENSION", "E_PROFILE")?;
    let external = rewrite(&bytes, |doc, _| {
        doc["extensionsRequired"] = json!(["KHR_texture_basisu"]);
        doc["extensionsUsed"] = json!(["KHR_texture_basisu"]);
        doc["images"][0] = json!({"uri":"../texture.ktx2"});
    })?;
    reject_import(&external, "E_EXTERNAL_UNSUPPORTED", "E_PROFILE")
}

#[test]
fn unknown_glb_chunks_are_preserved_and_sparse_accessors_are_refused() -> Result<()> {
    let bytes = hero()?;
    let sparse = rewrite(&bytes, |d, _| {
        d["accessors"][0]["sparse"] = json!({"count":1})
    })?;
    reject_import(&sparse, "E_SPARSE_UNSUPPORTED", "E_PROFILE")?;
    let mut opaque = bytes;
    opaque.extend(4u32.to_le_bytes());
    opaque.extend(b"TEST");
    opaque.extend([0, 1, 2, 3]);
    let len = u32::try_from(opaque.len())?;
    opaque[8..12].copy_from_slice(&len.to_le_bytes());
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("opaque.glb");
    let path = dir.path().join("opaque.forge.json");
    let copy = dir.path().join("copy.glb");
    fs::write(&src, &opaque)?;
    import(&src, &path)?;
    let project = Project::open(&path)?;
    assert_eq!(project.inspect()?["opaque_chunks"], true);
    export(&path, "exact", &copy)?;
    assert_eq!(fs::read(copy)?, opaque);
    rejected(
        plan(&path, &batch(&project.document.revision)),
        "E_OPAQUE_CHUNK",
    );
    rejected(decode(&opaque), "E_GLB");
    Ok(())
}
