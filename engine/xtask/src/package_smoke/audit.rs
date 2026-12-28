use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    os::unix::fs::MetadataExt,
    path::Path,
};

pub(super) const CANARY: &str = "r19-private-author-document-780d058d";

pub(super) fn dependencies() -> Result<Value> {
    let tree = crate::cargo::run(&[
        "tree",
        "--locked",
        "--offline",
        "--edges",
        "normal",
        "--prefix",
        "none",
        "--format",
        "{p}",
        "-p",
        "ronin-player",
    ])?;
    let packages = tree
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect::<BTreeSet<_>>();
    let runtime = packages
        .iter()
        .copied()
        .filter(|s| s.starts_with("ronin-"))
        .collect::<BTreeSet<_>>();
    for name in [
        "ronin-player",
        "ronin-game",
        "ronin-sim",
        "ronin-asset-io",
        "ronin-render",
        "ronin-platform",
        "ronin-script",
    ] {
        ensure!(
            runtime.contains(name),
            "E_DEPENDENCY: missing runtime crate {name}"
        );
    }
    for name in [
        "ronin-agent",
        "ronin-authoring",
        "ronin-cli",
        "ronin-compiler",
        "ronin-sdk",
        "ronin-templates",
        "ronin-testkit",
        "ronin-gltf",
        "ronin-geometry",
        "ronin-document",
        "ronin-fixtures",
        "rmcp",
        "pyo3",
        "napi",
        "reqwest",
        "xtask",
    ] {
        ensure!(
            !packages.contains(name),
            "E_DEPENDENCY: player includes {name}"
        );
    }
    ensure!(
        runtime.iter().all(|name| !name.starts_with("ronin-forge")),
        "E_DEPENDENCY: Forge in player"
    );
    Ok(json!({"edges":"normal","package_count":packages.len(),"runtime":runtime}))
}

pub(super) fn assets(project: &Path, scene: &str) -> Result<BTreeSet<String>> {
    let world = ronin_scene::load(project, scene)?.world;
    let mut ids = BTreeSet::new();
    for entity in world.query("Renderable")? {
        let name = world.component(&entity, "Renderable")?["asset"]
            .as_str()
            .context("E_REFERENCE: asset")?;
        ensure!(
            name.bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')),
            "E_REFERENCE: asset ID"
        );
        ids.insert(name.to_owned());
    }
    ensure!(!ids.is_empty(), "E_REFERENCE: expected runtime assets");
    Ok(ids)
}

fn files(
    root: &Path,
    dir: &Path,
    allowed: &BTreeSet<String>,
    seen: &mut BTreeSet<String>,
) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = path
            .strip_prefix(root)?
            .to_str()
            .context("E_PACKAGE: non-UTF8 file")?;
        if entry.file_type()?.is_dir() {
            let prefix = format!("{name}/");
            ensure!(
                allowed.iter().any(|expected| expected.starts_with(&prefix)),
                "E_PACKAGE: unexpected directory {name}"
            );
            files(root, &path, allowed, seen)?;
        } else {
            ensure!(
                entry.file_type()?.is_file()
                    && entry.metadata()?.nlink() == 1
                    && allowed.contains(name)
                    && seen.insert(name.into()),
                "E_PACKAGE: unapproved path or link {name}"
            );
        }
    }
    Ok(())
}

pub(super) fn hash(path: &Path) -> Result<String> {
    let mut hasher = blake3::Hasher::new();
    std::io::copy(&mut fs::File::open(path)?, &mut hasher)?;
    Ok(hasher.finalize().to_hex().to_string())
}

/// The expected inventory comes from the authored start scene, independently
/// of the package manifest. Never read a path supplied only by that manifest.
pub(super) fn inspect(
    root: &Path,
    version: &str,
    scene: &str,
    assets: &BTreeSet<String>,
    player_hash: &str,
) -> Result<Value> {
    let mut allowed = BTreeSet::from([
        "ronin-player".into(),
        "LEIA-ME.txt".into(),
        "THIRD_PARTY_NOTICES.txt".into(),
        "LICENCAS.txt".into(),
        "Ubuntu-Font.txt".into(),
        "Content/ronin.toml".into(),
        "Content/assets/manifest.json".into(),
        "Content/scripts/game.js".into(),
        format!("Content/scenes/{scene}.scene.json"),
        "manifest.json".into(),
        "checksums.blake3".into(),
    ]);
    for asset in assets {
        for filename in ["model.glb", "model.ronin.json"] {
            allowed.insert(format!("Content/assets/runtime/{asset}/{filename}"));
        }
    }
    if root.join("Content/input/actions.json").try_exists()? {
        allowed.insert("Content/input/actions.json".into());
    }
    let mut actual = BTreeSet::new();
    files(root, root, &allowed, &mut actual)?;
    ensure!(
        allowed == actual,
        "E_PACKAGE: missing {:?}",
        allowed.difference(&actual).collect::<Vec<_>>()
    );

    let raw = fs::read(root.join("manifest.json"))?;
    let manifest_hash = blake3::hash(&raw).to_hex().to_string();
    ensure!(
        fs::read_to_string(root.join("checksums.blake3"))?
            == format!("{manifest_hash}  manifest.json\n"),
        "E_PACKAGE_INTEGRITY: root checksum"
    );
    let document: Value = serde_json::from_slice(&raw)?;
    ensure!(
        document["game_version"] == version
            && document["schema_version"] == 1
            && document["engine_version"] == env!("CARGO_PKG_VERSION")
            && document["os"] == std::env::consts::OS
            && document["arch"] == std::env::consts::ARCH,
        "E_PACKAGE: unexpected version or platform"
    );
    allowed.remove("manifest.json");
    allowed.remove("checksums.blake3");
    let rows = document["files"]
        .as_array()
        .context("E_PACKAGE: file inventory")?;
    let mut hashes = BTreeMap::new();
    for row in rows {
        let name = row["path"].as_str().context("E_PACKAGE: missing path")?;
        ensure!(
            allowed.remove(name),
            "E_PACKAGE: duplicate or unexpected manifest path {name}"
        );
        let path = root.join(name);
        let bytes = path.metadata()?.len();
        ensure!(
            bytes > 0 && row["bytes"] == bytes,
            "E_PACKAGE: wrong length {name}"
        );
        let digest = hash(&path)?;
        ensure!(
            row["blake3"] == digest,
            "E_PACKAGE_INTEGRITY: digest of {name}"
        );
        if name == "LICENCAS.txt" {
            ensure!(
                fs::read_to_string(&path)?.ends_with(ronin_templates::RONIN_LICENSES),
                "E_LICENSE: missing Ronin terms"
            );
        }
        if name == "ronin-player" {
            ensure!(
                digest == player_hash,
                "E_PACKAGE: executable differs from release player"
            );
        } else if !name.ends_with(".glb") {
            let text = fs::read_to_string(&path)?;
            ensure!(
                !text.contains(CANARY),
                "E_PACKAGE: private file contents in {name}"
            );
            if name.ends_with("game.js") {
                ensure!(
                    !text.contains("sourceMappingURL=") && !text.contains("sourcesContent"),
                    "E_PACKAGE: embedded source map"
                );
            }
        }
        hashes.insert(name, digest);
    }
    ensure!(
        allowed.is_empty(),
        "E_PACKAGE: missing checksums for {allowed:?}"
    );
    let sealed: Value =
        serde_json::from_slice(&fs::read(root.join("Content/assets/manifest.json"))?)?;
    let mut required = assets.clone();
    for record in sealed["assets"]
        .as_array()
        .context("E_PACKAGE: runtime inventory")?
    {
        let id = record["id"].as_str().context("E_PACKAGE: asset id")?;
        let model = format!("assets/runtime/{id}/model.glb");
        ensure!(
            required.remove(id)
                && record["glb"] == model
                && record["source"] == model
                && record["manifest"] == format!("assets/runtime/{id}/model.ronin.json")
                && hashes
                    .get(format!("Content/{model}").as_str())
                    .is_some_and(|digest| record["source_hash"] == digest.as_str()),
            "E_PACKAGE: unresolved, stale or unused asset {id}"
        );
    }
    ensure!(
        required.is_empty() && sealed["schema_version"] == 1,
        "E_PACKAGE: incomplete runtime inventory"
    );
    Ok(
        json!({"project_id":document["project_id"],"game_version":version,"inventory":hashes,"manifest_blake3":manifest_hash,
        "files":actual.len(),"assets":assets,"scene":scene}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_requires_every_declared_asset_and_nothing_private() -> Result<()> {
        let t = tempfile::tempdir()?;
        let root = t.path();
        let source = "assets/runtime/tree/model.glb";
        let pair = "assets/runtime/tree/model.ronin.json";
        let byte_hash = blake3::hash(b"x").to_hex().to_string();
        let sealed = json!({"schema_version":1,"assets":[{"id":"tree","source":source,
            "source_hash":byte_hash, "glb":source,"manifest":pair}]});
        let mut rows = Vec::new();
        for name in [
            "ronin-player",
            "LEIA-ME.txt",
            "THIRD_PARTY_NOTICES.txt",
            "LICENCAS.txt",
            "Ubuntu-Font.txt",
            "Content/ronin.toml",
            "Content/scripts/game.js",
            "Content/scenes/start.scene.json",
            "Content/assets/manifest.json",
            &format!("Content/{source}"),
            &format!("Content/{pair}"),
        ] {
            let p = root.join(name);
            fs::create_dir_all(p.parent().unwrap())?;
            if name == "Content/assets/manifest.json" {
                fs::write(&p, serde_json::to_vec(&sealed)?)?;
            } else if name == "LICENCAS.txt" {
                fs::write(&p, ronin_templates::RONIN_LICENSES)?;
            } else {
                fs::write(&p, b"x")?;
            }
            rows.push(json!({"path":name,"bytes":p.metadata()?.len(),"blake3":hash(&p)?}));
        }
        let manifest = root.join("manifest.json");
        fs::write(
            &manifest,
            serde_json::to_vec(&json!({
                "schema_version":1,"engine_version":env!("CARGO_PKG_VERSION"),
                "os":std::env::consts::OS,"arch":std::env::consts::ARCH,
                "game_version":"1.0.0","project_id":"demo","files":rows
            }))?,
        )?;
        fs::write(
            root.join("checksums.blake3"),
            format!("{}  manifest.json\n", hash(&manifest)?),
        )?;
        let verify = || {
            inspect(
                root,
                "1.0.0",
                "start",
                &BTreeSet::from(["tree".into()]),
                &byte_hash,
            )
        };
        verify()?;
        let extra = root.join("Content/private.ts");
        fs::write(&extra, CANARY)?;
        assert!(verify().is_err());
        fs::remove_file(&extra)?;
        std::os::unix::fs::symlink("ronin-player", &extra)?;
        assert!(verify().is_err());
        fs::remove_file(extra)?;
        let model = root.join("Content").join(source);
        fs::write(&model, b"y")?;
        assert!(verify().is_err());
        fs::remove_file(&model)?;
        assert!(verify().is_err());
        fs::write(&model, b"x")?;
        verify()?;
        fs::write(manifest, b"{}")?;
        assert!(verify().is_err());
        Ok(())
    }
}
