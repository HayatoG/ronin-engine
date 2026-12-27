//! Load the *pair* before replacing the active revision. These hashes detect
//! corruption and mismatched files. Authenticity requires a trusted source.
use anyhow::{Context, Result, ensure};
use ronin_asset::{AssetBundle, Manifest};

fn hash(data: &[u8]) -> String {
    blake3::hash(data).to_hex().to_string()
}
fn seal(manifest: &Manifest) -> Result<String> {
    Ok(hash(&serde_json::to_vec(manifest)?))
}
pub fn encode_manifest(bundle: &AssetBundle, profile: &str, bytes: &[u8]) -> Result<Vec<u8>> {
    bundle.validate()?;
    let mut manifest = Manifest::new(bundle, profile, hash(bytes));
    manifest.integrity = seal(&manifest)?;
    let bytes = serde_json::to_vec(&manifest)?;
    ensure!(bytes.len() <= 256 << 20, "E_LIMIT: manifest");
    Ok(bytes)
}

pub fn load(glb: &[u8], sidecar: &[u8]) -> Result<AssetBundle> {
    ensure!(
        glb.len() <= 256 << 20 && sidecar.len() <= 256 << 20,
        "E_LIMIT: asset bytes"
    );
    let mut manifest: Manifest =
        serde_json::from_slice(sidecar).context("E_CONTRACT: invalid manifest")?;
    ensure!(
        manifest.version == ronin_asset::VERSION,
        "E_VERSION: unsupported manifest"
    );
    ensure!(
        manifest.blake3 == hash(glb),
        "E_INTEGRITY: GLB hash mismatch"
    );
    let integrity = std::mem::take(&mut manifest.integrity);
    ensure!(
        seal(&manifest)? == integrity,
        "E_INTEGRITY: manifest hash mismatch"
    );
    let mut bundle = crate::decode(glb)?;
    manifest.attach(&mut bundle)?;
    Ok(bundle)
}
