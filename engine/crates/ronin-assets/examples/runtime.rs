//! cargo run --locked -p ronin-assets --example runtime -- model.glb model.ronin.json
use anyhow::{Context, Result, ensure};
use ronin_assets::{AssetId, AssetSource, runtime::RuntimeSource};
use serde_json::{Value, json};
use std::{env, fs::File, io::Read, path::Path, process::ExitCode};

fn input(path: &Path) -> Result<Vec<u8>> {
    const LIMIT: u64 = 256 << 20;
    let file = File::open(path).with_context(|| format!("E_IO: open {}", path.display()))?;
    let metadata = file.metadata().context("E_IO: input metadata")?;
    ensure!(metadata.is_file(), "E_IO: expected a regular file");
    ensure!(metadata.len() <= LIMIT, "E_LIMIT: input exceeds 256 MiB");
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .context("E_IO: read input")?;
    ensure!(
        bytes.len() as u64 <= LIMIT,
        "E_LIMIT: input grew during read"
    );
    Ok(bytes)
}

fn inspect() -> Result<Value> {
    let args: Vec<_> = env::args_os()
        .skip(1)
        .filter(|arg| arg != "--json")
        .collect();
    ensure!(
        args.len() == 2,
        "E_USAGE: runtime MODEL.glb MODEL.ronin.json [--json]"
    );
    let glb = input(Path::new(&args[0]))?;
    let manifest = input(Path::new(&args[1]))?;
    let asset = RuntimeSource {
        glb: &glb,
        manifest: &manifest,
    }
    .prepare(AssetId::from("model"))?;
    let b = &asset.bundle;
    let mut vertices = 0;
    let mut indices = 0;
    for (mesh, buffer) in asset.cpu.buffers.iter().enumerate() {
        let data = asset.cpu_mesh(buffer.mesh, buffer.level)?;
        ensure!(
            data.primitives.len() == buffer.draws.len(),
            "E_REFERENCE: buffer {mesh}"
        );
        for draw in &buffer.draws {
            vertices += draw.vertices;
            indices += draw.indices;
        }
    }
    Ok(json!({
        "ok":true,"schema_version":1,"contract_version":b.version,
        "asset_id":asset.asset_id,"revision":asset.revision,
        "glb_blake3":blake3::hash(&glb).to_hex().to_string(),
        "manifest_blake3":blake3::hash(&manifest).to_hex().to_string(),
        "nodes":asset.bindings.len(),"meshes":b.meshes.len(),"materials":b.materials.len(),
        "skins":b.skins.len(),"clips":b.clips.len(),"colliders":asset.cpu.colliders.len(),"lods":b.lods.len(),
        "cpu":{"buffers":asset.cpu.buffers.len(),"vertices":vertices,"indices":indices,"matrices":asset.cpu.rest_world.len()}
    }))
}

fn main() -> ExitCode {
    match inspect() {
        Ok(value) => {
            println!("{value}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            let message = format!("{error:#}");
            let code = message
                .split_once(':')
                .map(|p| p.0)
                .filter(|c| c.starts_with("E_"))
                .unwrap_or("E_ASSET");
            let status = match code {
                "E_USAGE" => 2,
                "E_IO" | "E_LIMIT" => 6,
                _ => 3,
            };
            println!(
                "{}",
                json!({"ok":false,"schema_version":1,"code":code,"message":message})
            );
            ExitCode::from(status)
        }
    }
}
