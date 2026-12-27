use anyhow::{Result, ensure};
use ronin_asset::AssetBundle;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const CASES: [&str; 4] = ["chest", "door", "narrow", "hero"];

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

#[cfg(feature = "runtime")]
pub fn pair(name: &str) -> Result<(Vec<u8>, Vec<u8>)> {
    use std::io::Read;
    ensure!(CASES.contains(&name), "unknown sample");
    let root = examples().join("game").join(name);
    let read = |filename: &str| -> Result<Vec<u8>> {
        let mut bytes = vec![];
        fs::File::open(root.join(filename))?
            .take((256 << 20) + 1)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 256 << 20, "E_LIMIT: sample size");
        Ok(bytes)
    };
    Ok((read("model.glb")?, read("model.ronin.json")?))
}

#[cfg(feature = "runtime")]
pub fn load(name: &str) -> Result<AssetBundle> {
    let (glb, sidecar) = pair(name)?;
    ronin_asset_io::load(&glb, &sidecar)
}

#[cfg(all(feature = "authoring", not(feature = "runtime")))]
pub fn load(name: &str) -> Result<AssetBundle> {
    use anyhow::Context;
    use ronin_forge::bake::{BakeProfile, bake};
    ensure!(CASES.contains(&name), "unknown sample");
    if name == "hero" {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("hero.glb");
        let source = ronin_fixtures::generate()?
            .remove("hero.glb")
            .context("missing generated hero")?;
        fs::write(&path, source)?;
        return bake(&path, &BakeProfile::named("game-character")?);
    }
    let folder = if name == "chest" { "chest" } else { "door" };
    let path = examples().join(folder).join(format!("{name}.forge.json"));
    bake(&path, &BakeProfile::named("game-static")?)
}
