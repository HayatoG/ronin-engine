//! Assemble one immutable scene, its reachable assets and script in a private
//! directory. Publication is the only operation exposing a complete package.
use anyhow::{Context, Result, ensure};
use ronin_authoring::journal::Journal;
use ronin_project::{Project, distribution, read_local};
use ronin_scene::{Entity, Resolved, Scene};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

const PLAYER: &str = if cfg!(windows) {
    "ronin-player.exe"
} else {
    "ronin-player"
};

fn put(root: &Path, relative: &str, bytes: impl AsRef<[u8]>) -> Result<()> {
    use std::io::Write;
    let path = root.join(relative);
    fs::create_dir_all(path.parent().context("E_PATH")?)?;
    fs::File::create_new(path)?.write_all(bytes.as_ref())?;
    Ok(())
}

/// Rebuild the local ID tree from expanded IDs. Parent overrides can differ
/// from the ID tree, so retain the explicit resolved parent in either case.
fn resolve(scene: &Resolved) -> Result<(Scene, BTreeSet<String>)> {
    let mut rows = BTreeMap::new();
    let mut assets = BTreeSet::new();
    for id in scene.world.query("Transform")? {
        let item = scene.world.entity(&id)?;
        let mut fields = item.components.clone();
        if let Some(render) = fields.get("Renderable") {
            assets.insert(
                render["asset"]
                    .as_str()
                    .context("E_REFERENCE: renderable")?
                    .to_owned(),
            );
        }
        // Reinsert zero-value defaults via the registry on the player side.
        for (name, props) in &mut fields {
            let defaults = &ronin_world::registry()[name]["defaults"];
            props
                .as_object_mut()
                .context("E_COMPONENT")?
                .retain(|key, value| value != &defaults[key]);
        }
        fields.insert("Transform".into(), json!(item.transform));
        if let Some(parent) = &item.parent {
            fields.insert("Parent".into(), json!({"entity":parent}));
        }
        let name = id.0.rsplit('/').next().context("E_ID")?.to_owned();
        rows.insert(
            id.0,
            Entity {
                id: name,
                components: fields,
                ..Default::default()
            },
        );
    }
    let mut entities = Vec::new();
    while let Some((name, mut entity)) = rows.pop_last() {
        entity.children.reverse();
        match name.rsplit_once('/') {
            Some((parent, _)) => rows
                .get_mut(parent)
                .context("E_PARENT")?
                .children
                .push(entity),
            None => entities.push(entity),
        }
    }
    entities.reverse();
    Ok((
        Scene {
            schema_version: 1,
            scene_id: scene.scene_id.clone(),
            entities,
        },
        assets,
    ))
}

fn bake(
    root: &Path,
    content: &Path,
    p: &Project,
    used: &BTreeSet<String>,
    check: &impl Fn() -> Result<()>,
) -> Result<String> {
    let mut inventory = Vec::new();
    let mut licenses = String::from("Licenças declaradas dos recursos da cena\n");
    for id in used {
        check()?;
        let mut spec = p.manifest.get(id).context("E_REFERENCE: asset")?.clone();
        // Re-run the authoring pipeline. Never use a cached GLB without
        // validating the correspondence and verifying its sealed pair.
        let authored = ronin_forge_bridge::prepare_input(&root.join(&spec.source), &spec.profile)?;
        ensure!(
            ronin_forge_bridge::same_content(&authored, &p.assets[id].bundle),
            "E_INTEGRITY: source and bake disagree for {id}"
        );
        let glb = read_local(root, &spec.glb, 256 << 20)?;
        let meta = read_local(root, &spec.manifest, 256 << 20)?;
        spec.glb = format!("assets/runtime/{id}/model.glb");
        spec.manifest = format!("assets/runtime/{id}/model.ronin.json");
        spec.source = spec.glb.clone();
        spec.source_hash = blake3::hash(&glb).to_hex().to_string();
        put(content, &spec.glb, glb)?;
        put(content, &spec.manifest, meta)?;
        ensure!(
            !spec.license.chars().any(char::is_control) && spec.license.len() <= 512,
            "E_LICENSE: {id}"
        );
        licenses.push_str(&format!("\n{id} · {} · {}\n", spec.license, spec.profile));
        inventory.push(spec);
    }
    put(
        content,
        "assets/manifest.json",
        serde_json::to_vec_pretty(&json!({"schema_version":1,"assets":inventory}))?,
    )?;
    Ok(licenses)
}

fn configure(content: &Path, p: &Project, scene: &Scene) -> Result<()> {
    let entry = format!("scenes/{}.scene.json", scene.scene_id);
    let mut conf = json!({
        "project":{"schema_version":1,"id":p.id,"entry_scene":entry},
        "gameplay":{"language":"javascript","entry":"scripts/game.js","sdk_major":p.sdk_major},
        "simulation":{"seed":p.seed,"tick_hz":p.tick_hz},
        "assets":{"manifest":"assets/manifest.json"}
    });
    if let Some(title) = &p.title {
        conf["project"]["title"] = json!(title);
    }
    let mut conf = toml::Table::try_from(conf)?;
    if let Some(hud) = &p.presentation {
        conf.insert("presentation".into(), toml::Value::try_from(hud)?);
    }
    if !p.routes.is_empty() {
        conf.insert("routes".into(), toml::Value::try_from(&p.routes)?);
    }
    put(content, "ronin.toml", toml::to_string(&conf)?)?;
    put(content, &entry, serde_json::to_vec(scene)?)
}

fn support(stage: &Path, p: &Project, version: &str, mut licenses: String) -> Result<()> {
    let exe = std::env::current_exe()?;
    let bin = exe.parent().context("E_PLAYER: executable path")?;
    let player = bin.join(PLAYER);
    ensure!(
        fs::symlink_metadata(&player).is_ok_and(|m| m.is_file()),
        "E_PLAYER: missing host player in the SDK"
    );
    fs::copy(&player, stage.join(PLAYER))?;
    let notices = read_local(bin, "ronin-notices/player.txt", 32 << 20)
        .context("E_PLAYER: missing third-party notices, install the complete SDK")?;
    ensure!(!notices.is_empty(), "E_LICENSE: empty third-party notices");
    put(stage, "THIRD_PARTY_NOTICES.txt", notices)?;
    put(
        stage,
        "Ubuntu-Font.txt",
        include_bytes!("../../../notices/Ubuntu-Font.txt"),
    )?;
    licenses.push_str("\nLicenseRef-Ronin-Local indica que não foi declarada licença de redistribuição. Consulte o titular. Os avisos das bibliotecas estão em THIRD_PARTY_NOTICES.txt e os da fonte em Ubuntu-Font.txt.\n");
    licenses.push('\n');
    licenses.push_str(ronin_templates::RONIN_LICENSES);
    put(stage, "LICENCAS.txt", licenses)?;
    let title = p.title.as_deref().unwrap_or(&p.id);
    let saves = match std::env::consts::OS {
        "macos" => "~/Library/Application Support",
        "windows" => "%LOCALAPPDATA%",
        _ => "$XDG_DATA_HOME ou ~/.local/share",
    };
    put(
        stage,
        "LEIA-ME.txt",
        format!(
            "{title} · {version}\nRonin Engine {} · {} {}\n\nEste pacote local não foi publicado nem assinado para distribuição. Mantenha a pasta inteira junta. Abra {PLAYER} no Finder ou, no Terminal desta pasta, execute ./{PLAYER}\n\nEnter inicia. Caminhe com WASD, oriente a câmera com o mouse e pressione E para interagir. Esc abre o menu para pausar, salvar ou carregar. R reinicia.\n\nO progresso fica em {saves}/Ronin/{}/save.json. Para atualizar, instale a nova pasta separadamente. Preserve o save e sua cópia .bak. Uma mudança de conteúdo pode impedir a retomada. Para desinstalar, remova esta pasta. Remova os saves separadamente apenas se quiser apagar o progresso.\n\nMantenha o manifesto e os checksums originais. Em caso de erro de integridade, recupere o pacote completo de uma origem confiável. Consulte LICENCAS.txt.\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            p.id
        ),
    )
}

fn empty_or_absent(out: &Path) -> Result<bool> {
    match fs::symlink_metadata(out) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
        Ok(m) => {
            ensure!(
                m.is_dir() && fs::read_dir(out)?.next().is_none(),
                "E_CONFLICT: use a fresh or empty output directory"
            );
            Ok(true)
        }
    }
}

fn destination(root: &Path, out: &Path, bound: bool) -> Result<(PathBuf, bool)> {
    ensure!(out.file_name().is_some(), "E_PATH: expected output folder");
    let base = out
        .parent()
        .filter(|s| !s.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if bound {
        // A remote client may select a request ID, never the output path.
        let d = root.join("dist");
        if let Err(e) = fs::create_dir(&d)
            && e.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(e.into());
        }
        ensure!(
            fs::symlink_metadata(&d)?.is_dir() && base == d,
            "E_PATH: expected local dist/"
        );
    }
    let project = root.canonicalize()?;
    let full = std::path::absolute(base)?;
    let mut nearest = full.as_path();
    while !nearest.try_exists()? {
        nearest = nearest.parent().context("E_PATH: output parent")?;
    }
    let mut folder = nearest.canonicalize()?;
    for ancestor in folder.ancestors() {
        ensure!(
            !(ancestor.join("manifest.json").is_file()
                && (ancestor.join("checksums.blake3").is_file()
                    || ancestor.join("Content").is_dir())),
            "E_CONFLICT: cannot build inside an existing release"
        );
    }
    for item in full.strip_prefix(nearest)?.components() {
        ensure!(
            matches!(item, std::path::Component::Normal(_)),
            "E_PATH: ambiguous new folder"
        );
        folder.push(item);
    }
    let path = folder.join(out.file_name().unwrap());
    ensure!(
        !path.starts_with(&project) || path.starts_with(project.join("dist")),
        "E_PATH: use dist/ for in-project releases"
    );
    fs::create_dir_all(&folder)?;
    let empty = empty_or_absent(&path)?;
    Ok((path, empty))
}

/// The project is trusted authoring input. A build rechecks the project under
/// the authoring lock and never refreshes or overwrites the editor's bundle.
pub fn package(
    root: &Path,
    out: &Path,
    version: &str,
    expected: Option<(&str, &str)>,
    check: impl Fn() -> Result<()>,
) -> Result<Value> {
    check()?;
    ensure!(
        version.len() <= 64
            && version.split('.').count() == 3
            && version
                .split('.')
                .all(|n| n.parse::<u32>().is_ok_and(|v| v.to_string() == n)),
        "E_VERSION: use major.minor.patch"
    );
    let lock = Journal::open(root)?;
    let p = ronin_project::load(root)?;
    let revision = lock.revision(&p.revision);
    if let Some((project, etag)) = expected {
        ensure!(project == p.id, "E_PROJECT: wrong project");
        ensure!(etag == revision, "E_REVISION_CONFLICT: current {revision}");
    }
    ensure!(
        p.language == "typescript",
        "E_CAPABILITY: release builds require TypeScript gameplay"
    );
    let (to, existing) = destination(root, out, expected.is_some())?;
    let scene = ronin_scene::load(root, &p.scene)?;
    ronin_scene::bindings::map(&scene, &p.assets)?;
    let (resolved, mut used) = resolve(&scene)?;
    let mut destinations = BTreeMap::new();
    for route in p.routes.values() {
        if route.to == p.scene || destinations.contains_key(&route.to) {
            continue;
        }
        check()?;
        let target = ronin_scene::load(root, &route.to)?;
        ronin_scene::bindings::map(&target, &p.assets)?;
        ensure!(
            target.world.contains(&"player".into()),
            "E_ROUTE: missing player in {}",
            route.to
        );
        let (doc, resources) = resolve(&target)?;
        used.extend(resources);
        destinations.insert(route.to.clone(), doc);
    }
    check()?;
    let js = ronin_compiler::for_player(root, &p.entry, ronin_sdk::implementation(p.sdk_major)?)?;
    check()?;
    let mut reply = None;
    let mut stage = |dir: &Path| -> Result<()> {
        let content = dir.join("Content");
        configure(&content, &p, &resolved)?;
        for (name, doc) in &destinations {
            put(
                &content,
                &format!("scenes/{name}.scene.json"),
                serde_json::to_vec(doc)?,
            )?;
        }
        put(&content, "scripts/game.js", js.as_bytes())?;
        let notices = bake(root, &content, &p, &used, &check)?;
        support(dir, &p, version, notices)?;
        let manifest = distribution::seal(dir, &p.id, version)?;
        let (verified, runtime) = distribution::open(dir)?;
        ensure!(
            manifest == verified
                && runtime.assets.len() == used.len()
                && used.iter().all(|id| runtime
                    .assets
                    .get(id)
                    .is_some_and(|asset| p.assets[id].revision == asset.revision)),
            "E_INTEGRITY: sealed asset mismatch"
        );
        ensure!(
            ronin_scene::load(&content, &p.scene)?.world.snapshot() == scene.world.snapshot(),
            "E_INTEGRITY: packaged scene differs from resolved scene"
        );
        ensure!(
            runtime.title == p.title && runtime.presentation == p.presentation,
            "E_INTEGRITY: packaged presentation differs from project"
        );
        for name in destinations.keys() {
            let installed = ronin_scene::load(&content, name)?;
            ronin_scene::bindings::map(&installed, &runtime.assets)?;
            ensure!(
                installed.world.snapshot() == ronin_scene::load(root, name)?.world.snapshot(),
                "E_INTEGRITY: packaged destination differs: {name}"
            );
        }
        let runtime_revision = runtime.revision.clone();
        let mut game = ronin_game::Game::from_project(&content, runtime, &p.scene, p.seed)?;
        game.step(&Default::default())?;
        let files = manifest["files"].as_array().context("E_MANIFEST: files")?;
        let size = files
            .iter()
            .filter_map(|v| v["bytes"].as_u64())
            .sum::<u64>();
        reply = Some(json!({
            "revision":revision,"project_id":p.id,"game_version":version,"runtime_revision":runtime_revision,
            "os":std::env::consts::OS,"arch":std::env::consts::ARCH,"scene":p.scene,"assets":used,
            "artifacts":[out.join("manifest.json"),out.join(PLAYER)],
            "metrics":{"payload_bytes":size,"files":files.len(),"entities":scene.world.len(),"assets":used.len(),"omitted_assets":p.assets.len()-used.len()},
            "script_blake3":blake3::hash(js.as_bytes()).to_hex().to_string(),
            "manifest_blake3":blake3::hash(&fs::read(dir.join("manifest.json"))?).to_hex().to_string(),
            "distribution":"local","signed_for_distribution":false
        }));
        ensure!(
            ronin_project::load(root)?.revision == p.revision,
            "E_REVISION_CONFLICT: source changed while building"
        );
        check()
    };
    if existing {
        // Templates include an empty dist/. On POSIX rename replaces only
        // empty directories atomically and refuses to overwrite user files.
        let pending = tempfile::tempdir_in(to.parent().context("E_PATH")?)?;
        stage(pending.path())?;
        ensure!(empty_or_absent(&to)?, "E_CONFLICT: destination changed");
        fs::rename(pending.path(), &to)?;
    } else {
        ronin_forge_bridge::source::install_project(&to, &mut stage)?;
    }
    reply.context("E_PACKAGE: missing receipt")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packaged_configuration_preserves_title_and_presentation() -> Result<()> {
        let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        for id in ["courtyard", "lanterns"] {
            let root = examples.join(id);
            let project = ronin_project::load(&root)?;
            let (scene, used) = resolve(&ronin_scene::load(&root, &project.scene)?)?;
            let dir = tempfile::tempdir()?;
            let content = dir.path();
            configure(content, &project, &scene)?;
            put(
                content,
                distribution::SCRIPT,
                &project.program.as_ref().unwrap().js,
            )?;
            bake(&root, content, &project, &used, &|| Ok(()))?;
            let installed = ronin_project::load_runtime(content)?;
            assert_eq!(installed.language, "javascript");
            assert!(installed.title.is_some() && installed.presentation.is_some());
            assert_eq!(installed.title, project.title);
            assert_eq!(installed.presentation, project.presentation);
        }
        Ok(())
    }

    #[test]
    fn confines_outputs_and_preserves_existing_files() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path();
        let out = path.join("dist");
        assert!(destination(path, &path.join("src"), false).is_err());
        assert!(!destination(path, &out, false)?.1);
        fs::create_dir(&out)?;
        assert!(destination(path, &out, false)?.1);
        fs::write(out.join("user.txt"), "keep")?;
        assert!(destination(path, &out, false).is_err());
        assert_eq!(fs::read_to_string(out.join("user.txt"))?, "keep");
        assert!(destination(path, &path.join("another/child"), true).is_err());
        assert!(destination(path, &out.join("child"), true).is_ok());
        fs::write(out.join("manifest.json"), "{}")?;
        fs::write(out.join("checksums.blake3"), "seal")?;
        assert!(destination(path, &out.join("child/nested"), false).is_err());
        assert!(destination(path, &out.join("session"), true).is_err());
        assert!(!out.join("child").exists());
        Ok(())
    }
    #[cfg(unix)]
    #[test]
    fn session_refuses_linked_dist() -> Result<()> {
        let root = tempfile::tempdir()?;
        let external = tempfile::tempdir()?;
        let dist = root.path().join("dist");
        std::os::unix::fs::symlink(external.path(), &dist)?;
        assert!(destination(root.path(), &dist.join("escape"), true).is_err());
        assert!(fs::read_dir(external.path())?.next().is_none());
        Ok(())
    }
}
