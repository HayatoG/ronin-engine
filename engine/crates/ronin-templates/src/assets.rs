//! Original Forge sources and the corresponding M12 distribution pairs.
use super::*;
use ronin_assets::{AssetSource, runtime::RuntimeSource};
use ronin_forge_bridge::source::hero_bytes;

macro_rules! pair {
    ($name:literal) => {
        RuntimeSource {
            glb: include_bytes!(concat!("../../../../examples/game/", $name, "/model.glb")),
            manifest: include_bytes!(concat!(
                "../../../../examples/game/",
                $name,
                "/model.ronin.json"
            )),
        }
    };
}

pub(super) fn install(root: &Path) -> Result<Vec<Value>> {
    let checksums: Value =
        serde_json::from_str(include_str!("../../../../examples/game/checksums.json"))?;
    let hero = hero_bytes()?;
    let embedded = [
        ("hero", "hero", hero.as_slice(), pair!("hero")),
        (
            "gate_frame",
            "door",
            include_bytes!("../../../../examples/door/door.forge.json").as_slice(),
            pair!("door"),
        ),
        (
            "narrow",
            "narrow",
            include_bytes!("../../../../examples/door/narrow.forge.json").as_slice(),
            pair!("narrow"),
        ),
        (
            "chest_oak",
            "chest",
            include_bytes!("../../../../examples/chest/chest.forge.json").as_slice(),
            pair!("chest"),
        ),
    ];
    let mut entries = Vec::new();
    for (id, fixture, bytes, runtime) in embedded {
        let (ext, profile) = if id == "hero" {
            ("glb", "game-character")
        } else {
            ("forge.json", "game-static")
        };
        let source = format!("assets/source/{id}.{ext}");
        let out = format!("assets/runtime/{id}");
        let info: Value = serde_json::from_slice(runtime.manifest)?;
        ensure!(info["profile"] == profile, "E_PROFILE: {id}");
        runtime.prepare(id.into())?;
        fs::write(root.join(&source), bytes)?;
        fs::create_dir(root.join(&out))?;
        for (name, data) in [
            ("model.glb", runtime.glb),
            ("model.ronin.json", runtime.manifest),
        ] {
            ensure!(
                checksums["algorithm"] == "blake3"
                    && checksums["files"][format!("{fixture}/{name}")]
                        == blake3::hash(data).to_hex().as_str(),
                "E_INTEGRITY: {fixture}/{name}"
            );
            fs::write(root.join(&out).join(name), data)?;
        }
        entries.push(json!({
            "id":id,"source":source,"source_hash":blake3::hash(bytes).to_hex().as_str(),
            "profile":profile,"license":"LicenseRef-Ronin-Local",
            "glb":format!("{out}/model.glb"),"manifest":format!("{out}/model.ronin.json")
        }));
    }
    // The template is a copy of the recorded game. Regenerating the garden
    // from platform trigonometry gives different source hashes on Linux and macOS.
    // Use the authored bytes and the matching sealed runtime pair together.
    macro_rules! prop {
        ($id:literal) => {{
            const ASSET: &[u8] = include_bytes!(concat!(
                "../../../examples/courtyard/assets/source/",
                $id,
                ".forge.json"
            ));
            const MODEL: &[u8] = include_bytes!(concat!(
                "../../../examples/courtyard/assets/runtime/",
                $id,
                "/model.glb"
            ));
            const MANIFEST: &[u8] = include_bytes!(concat!(
                "../../../examples/courtyard/assets/runtime/",
                $id,
                "/model.ronin.json"
            ));
            (
                $id,
                ASSET,
                RuntimeSource {
                    glb: MODEL,
                    manifest: MANIFEST,
                },
            )
        }};
    }
    let inventory: Value = serde_json::from_str(include_str!(
        "../../../examples/courtyard/assets/manifest.json"
    ))?;
    for (id, bytes, runtime) in [
        prop!("key"),
        prop!("altar"),
        prop!("floor"),
        prop!("wall"),
        prop!("garden"),
    ] {
        let spec = inventory["assets"]
            .as_array()
            .context("E_MANIFEST: assets")?
            .iter()
            .find(|row| row["id"] == id)
            .context("E_MANIFEST: missing prop")?;
        let source = format!("assets/source/{id}.forge.json");
        let out = format!("assets/runtime/{id}");
        ensure!(
            spec["source_hash"] == blake3::hash(bytes).to_hex().as_str()
                && spec["source"] == source
                && spec["glb"] == format!("{out}/model.glb")
                && spec["manifest"] == format!("{out}/model.ronin.json"),
            "E_INTEGRITY: {id}"
        );
        runtime.prepare(id.into())?;
        fs::write(root.join(&source), bytes)?;
        fs::create_dir(root.join(&out))?;
        fs::write(root.join(&out).join("model.glb"), runtime.glb)?;
        fs::write(root.join(&out).join("model.ronin.json"), runtime.manifest)?;
        entries.push(spec.clone());
    }
    // The generator is for new projects. Optimized builds may round its
    // trigonometry differently, invalidating the recorded asset revision.
    entries.push(ronin_forge_bridge::avatar::install_source(
        root,
        include_bytes!("../../../examples/courtyard/assets/source/ronin.glb"),
    )?);
    Ok(entries)
}
