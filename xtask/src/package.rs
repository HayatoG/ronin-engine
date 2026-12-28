//! Build the host CLI, stage a self-contained release and exercise the extracted
//! executable before making the local archive and digest visible.
use anyhow::{Context, Result, bail, ensure};
use clap::Parser;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env::{
        self,
        consts::{ARCH, EXE_SUFFIX, OS},
    },
    fs::{self, File, FileTimes},
    path::{Path, PathBuf},
    process::Command,
    time::SystemTime,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SUMS: &str = "CHECKSUMS.blake3";
const HERO: &str = "fixtures/generated/hero.glb";
const BATCH: &str = "examples/helmet/scale.json";
const CHEST: &str = "examples/chest/chest.forge.json";
type Files = BTreeMap<String, String>;

#[derive(Parser)]
#[command(name = "cargo xtask package")]
struct Options {
    #[arg(long)]
    out: Option<PathBuf>,
}

fn executable() -> Result<PathBuf> {
    // Cargo reports the actual artifact path, including CARGO_TARGET_DIR
    // and any target-specific subdirectory from local Cargo configuration.
    let result = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args([
            "build",
            "--release",
            "--locked",
            "--offline",
            "-p",
            "ronin-cli",
            "--message-format=json-render-diagnostics",
        ])
        .output()?;
    ensure!(
        result.status.success(),
        "offline release build: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    for line in result
        .stdout
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
    {
        let record: Value = serde_json::from_slice(line)?;
        if record["reason"] == "compiler-artifact"
            && record["target"]["name"] == "ronin-forge"
            && let Some(path) = record["executable"].as_str()
        {
            return Ok(PathBuf::from(path).canonicalize()?);
        }
    }
    bail!("Cargo did not return the ronin-forge executable")
}

fn digest(path: &Path) -> Result<String> {
    let mut h = blake3::Hasher::new();
    std::io::copy(&mut File::open(path)?, &mut h)?;
    Ok(h.finalize().to_hex().to_string())
}

fn walk(dir: &Path, skip_hidden: bool, visit: &mut impl FnMut(&Path) -> Result<()>) -> Result<()> {
    ensure!(
        dir.symlink_metadata()?.is_dir(),
        "expected a real directory: {}",
        dir.display()
    );
    for item in fs::read_dir(dir)? {
        let item = item?;
        let name = item.file_name();
        let name = name.to_str().context("non-UTF-8 package entry")?;
        if skip_hidden && name.starts_with('.') {
            continue;
        }
        ensure!(
            !name.contains('\\') && !name.chars().any(char::is_control),
            "unsafe archive path"
        );
        let ty = item.file_type()?;
        if ty.is_dir() {
            walk(&item.path(), skip_hidden, visit)?;
        } else {
            ensure!(
                ty.is_file(),
                "links and devices are not package inputs: {name}"
            );
            visit(&item.path())?;
        }
    }
    Ok(())
}

fn inventory(root: &Path) -> Result<Files> {
    let mut files = Files::new();
    walk(root, false, &mut |file| {
        let relative = file
            .strip_prefix(root)?
            .to_str()
            .context("package path encoding")?
            .replace('\\', "/");
        files.insert(relative, digest(file)?);
        Ok(())
    })?;
    Ok(files)
}

fn checksums(files: &Files) -> String {
    files
        .iter()
        .map(|(name, hash)| format!("{hash}  {name}\n"))
        .collect()
}

fn write_file(target: &Path, data: &[u8], executable: bool) -> Result<()> {
    fs::create_dir_all(target.parent().context("missing target parent")?)?;
    use std::io::Write;
    let mut file = File::create_new(target)?;
    file.write_all(data)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(if executable {
            0o755
        } else {
            0o644
        }))?;
    }
    #[cfg(not(unix))]
    let _ = executable;
    file.set_times(FileTimes::new().set_modified(SystemTime::UNIX_EPOCH))?;
    Ok(())
}

fn stage(root: &Path, bin: &Path) -> Result<Files> {
    let copy = |source: &Path| -> Result<()> {
        ensure!(
            source
                .symlink_metadata()
                .with_context(|| format!("missing release input {}", source.display()))?
                .is_file(),
            "not a regular input: {}",
            source.display()
        );
        let mut bytes = fs::read(source)?;
        if source == Path::new("fixtures/manifest.json") {
            // Preserve the sealed F4 inventory in the checkout. Newly packaged
            // procedural fixtures carry the license of this revision.
            let mut catalog: Value = serde_json::from_slice(&bytes)?;
            catalog["license"] = json!(env!("CARGO_PKG_LICENSE"));
            bytes = serde_json::to_vec_pretty(&catalog)?;
        }
        ensure!(
            !bytes.is_empty(),
            "empty package input: {}",
            source.display()
        );
        write_file(
            &root.join(source),
            &bytes,
            source.extension().is_some_and(|s| s == "sh"),
        )
    };
    for file in [
        "README.md",
        "CONTRIBUTING.md",
        "SECURITY.md",
        "CHANGELOG.md",
        "THIRD_PARTY_NOTICES.txt",
        "LICENSE-MIT",
        "LICENSE-APACHE",
        "LICENSE-STATUS.md",
        "fixtures/manifest.json",
    ] {
        copy(Path::new(file))?;
    }
    for dir in ["docs", "examples", "schemas"] {
        walk(Path::new(dir), true, &mut |p| copy(p))?;
    }
    let generated = ronin_fixtures::generate()?;
    let hero = generated.get("hero.glb").context("missing hero fixture")?;
    let catalog: Value = serde_json::from_slice(&fs::read(root.join("fixtures/manifest.json"))?)?;
    ensure!(
        catalog["files"]["hero.glb"]["blake3"] == ronin_forge::hash(hero),
        "stale hero fixture"
    );
    write_file(&root.join(HERO), hero, false)?;
    write_file(
        &root.join(format!("bin/ronin-forge{EXE_SUFFIX}")),
        &fs::read(bin)?,
        true,
    )?;
    let mut files = inventory(root)?;
    write_file(&root.join(SUMS), checksums(&files).as_bytes(), false)?;
    files.insert(SUMS.into(), digest(&root.join(SUMS))?);
    Ok(files)
}

fn tar() -> Command {
    let mut cmd = Command::new("tar");
    cmd.env_remove("TAR_OPTIONS")
        .env_remove("GZIP")
        .env("COPYFILE_DISABLE", "1");
    cmd
}

fn archive(base: &Path, name: &str, files: &Files, destination: &Path) -> Result<()> {
    let version = tar()
        .arg("--version")
        .output()
        .context("install system tar")?;
    let mut cmd = tar();
    cmd.current_dir(base)
        .arg("-czf")
        .arg(destination)
        .arg("--format=ustar");
    let description = String::from_utf8_lossy(&version.stdout);
    if description.contains("bsdtar") {
        cmd.args([
            "--uid=0",
            "--gid=0",
            "--uname=root",
            "--gname=root",
            "--no-xattrs",
            "--no-acls",
            "--no-fflags",
            "--options=gzip:!timestamp",
        ]);
    } else if description.contains("GNU tar") {
        cmd.args(["--owner=0", "--group=0", "--numeric-owner", "--mtime=@0"]);
    } else {
        bail!("package requires bsdtar or GNU tar");
    }
    // Explicit sorted file arguments avoid directory metadata and accidental
    // inclusion of work files, the archive itself or platform-specific dotfiles.
    cmd.args(files.keys().map(|f| format!("{name}/{f}")));
    let result = cmd.output()?;
    ensure!(
        result.status.success(),
        "tar create: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(())
}

fn extract(archive: &Path, destination: &Path, name: &str, expected: &Files) -> Result<PathBuf> {
    fs::create_dir(destination)?;
    let result = tar()
        .args(["-xzf"])
        .arg(archive)
        .arg("-C")
        .arg(destination)
        .output()?;
    ensure!(
        result.status.success(),
        "tar extract: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let root = destination.join(name);
    ensure!(
        fs::read_dir(destination)?.count() == 1 && inventory(&root)? == *expected,
        "archive file set or BLAKE3 mismatch"
    );
    Ok(root)
}

/// This process has neither the source checkout nor any build tools on its
/// search path. All resources are resolved from the extracted archive.
struct Client {
    work: PathBuf,
    home: PathBuf,
    bin: PathBuf,
    commands: Vec<String>,
}

impl Client {
    fn invoke(&mut self, args: &[&str]) -> Result<Value> {
        let result = Command::new(&self.bin)
            .current_dir(&self.work)
            .env_clear()
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("TEMP", &self.home)
            .env("TMP", &self.home)
            .env("TMPDIR", &self.home)
            .args(args)
            .arg("--json")
            .output()
            .with_context(|| format!("cannot start extracted CLI for {args:?}"))?;
        let response: Value = serde_json::from_slice(&result.stdout).with_context(|| {
            format!(
                "invalid CLI JSON for {args:?}: {}",
                String::from_utf8_lossy(&result.stderr)
            )
        })?;
        ensure!(
            result.status.success() && response["ok"] == true && response["schema_version"] == 1,
            "T18 {args:?}: {response}"
        );
        self.commands.push(args.join(" "));
        Ok(response)
    }

    fn hash(&self, path: &str) -> Result<String> {
        digest(&self.work.join(path))
    }

    fn helmet(&mut self, package: &str) -> Result<Value> {
        let hero = format!("{package}/{HERO}");
        let batch = format!("{package}/{BATCH}");
        let project = "hero.forge.json";
        let source = self.hash(&hero)?;
        let info = self.invoke(&["inspect", &hero])?;
        let helmet = info["nodes"]
            .as_array()
            .context("nodes")?
            .iter()
            .find(|n| n["name"] == "Helmet" && n["eligible"] == true)
            .context("no editable Helmet")?;
        let index = helmet["index"].as_u64().context("Helmet index")?;
        let expected = json!([format!("/nodes/{index}/scale")]);
        let imported = self.invoke(&["import", &hero, "--out", project])?;
        ensure!(
            imported["source_hash"] == source && info["source_hash"] == source,
            "source hash"
        );
        self.invoke(&["export", project, "--policy", "exact", "--out", "exact.glb"])?;
        ensure!(self.hash("exact.glb")? == source, "exact copy mismatch");
        let initial = self.hash(project)?;
        let plan = self.invoke(&["plan", project, "--batch", &batch])?;
        ensure!(
            plan["changed"] == expected && self.hash(project)? == initial,
            "plan modified the project or targeted an unexpected path"
        );
        let applied = self.invoke(&["apply", project, "--batch", &batch])?;
        ensure!(
            applied["changed"] == expected
                && applied["revision_before"] == imported["revision"]
                && applied["revision"] != imported["revision"]
                && self.hash(project)? != initial,
            "apply did not commit the planned revision"
        );
        let after = "hero-v2.glb";
        self.invoke(&["export", project, "--policy", "strict", "--out", after])?;
        let verify = self.invoke(&["verify", &hero, after, "--batch", &batch])?;
        let edited = self.hash(after)?;
        ensure!(
            edited != source
                && applied["hash"] == edited
                && verify["hash"] == edited
                && verify["changed"] == expected
                && verify["metrics"]["vertex_checks"]
                    .as_u64()
                    .is_some_and(|v| v > 0),
            "strict verification mismatch"
        );
        let (doc, _) = ronin_gltf::parse(&fs::read(self.work.join(after))?)?;
        let scale: &Value = &doc["nodes"][index as usize]["scale"];
        ensure!(
            scale.as_array().is_some_and(|m| m.len() == 3
                && m.iter()
                    .all(|v| v.as_f64().is_some_and(|s| (s - 1.15).abs() < 1e-5))),
            "wrong helmet scale"
        );
        Ok(
            json!({"source_blake3":source,"exact_blake3":source,"edited_blake3":edited,"changed":expected,"metrics":verify["metrics"]}),
        )
    }

    fn chest(&mut self, package: &str) -> Result<Value> {
        let recipe = format!("{package}/{CHEST}");
        let build = self.invoke(&["build", &recipe, "--out", "chest.glb"])?;
        let built = self.hash("chest.glb")?;
        ensure!(build["hash"] == built, "chest build hash");
        let preview = self.invoke(&[
            "preview",
            "chest.glb",
            "--backend",
            "cpu",
            "--views",
            "front,side,top,iso",
            "--size",
            "256",
            "--out",
            "views",
        ])?;
        ensure!(preview["source_hash"] == built, "preview source mismatch");
        for view in ["front", "side", "top", "iso"] {
            for suffix in ["", "-depth", "-ids", "-normals"] {
                let png = self.work.join(format!("views/{view}{suffix}.png"));
                ensure!(
                    image::image_dimensions(png)? == (256, 256),
                    "preview dimensions"
                );
            }
        }
        let sheet = image::open(self.work.join("views/sheet.png"))?.to_rgb8();
        ensure!(
            sheet.dimensions() == (512, 512) && sheet.pixels().any(|p| p != sheet.get_pixel(0, 0)),
            "empty preview"
        );
        let baked = self.invoke(&["bake", &recipe, "--profile", "game-static", "--out", "game"])?;
        let read = |file: &str| -> Result<Value> {
            Ok(serde_json::from_slice(&fs::read(self.work.join(file))?)?)
        };
        let manifest = read("game/model.ronin.json")?;
        let report = read("game/report.json")?;
        let digest = self.hash("game/model.glb")?;
        ensure!(
            baked["hash"] == digest
                && manifest["blake3"] == digest
                && report["hash"] == digest
                && manifest["revision"] == build["revision"]
                && manifest["profile"] == "game-static"
                && manifest["clips"]["open"].is_number()
                && ["lods", "colliders"]
                    .into_iter()
                    .all(|k| manifest[k].as_array().is_some_and(|a| !a.is_empty())),
            "invalid baked chest or manifest"
        );
        let bytes = fs::read(self.work.join("game/model.glb"))?;
        let (doc, raw) = ronin_gltf::borrowed(&bytes)?;
        ronin_gltf::validate(&doc, raw.bin)?;
        ensure!(
            doc["extras"]["ronin"]["revision"] == manifest["revision"],
            "GLB revision"
        );
        Ok(
            json!({"built_blake3":built,"sheet_blake3":self.hash("views/sheet.png")?,"model_blake3":digest,
            "manifest_blake3":self.hash("game/model.ronin.json")?,"profile":manifest["profile"],"metrics":report["metrics"]}),
        )
    }
}

fn smoke_test(archive: &Path, name: &str, files: &Files) -> Result<Value> {
    let isolated = tempfile::Builder::new()
        .prefix("Ronin Forge T18 ")
        .tempdir()?;
    let base = isolated.path().canonicalize()?;
    let root = extract(archive, &base.join("install"), name, files)?;
    let mut client = Client {
        bin: root.join(format!("bin/ronin-forge{EXE_SUFFIX}")),
        work: base.join("work"),
        home: base.join("home"),
        commands: vec![],
    };
    fs::create_dir(&client.work)?;
    fs::create_dir(&client.home)?;
    let capabilities = client.invoke(&["capabilities"])?;
    ensure!(
        capabilities["version"] == VERSION && capabilities["requires_display"] == false,
        "wrong packaged version or mode"
    );
    let package = format!("../install/{name}");
    let helmet = client.helmet(&package)?;
    let chest = client.chest(&package)?;
    ensure!(
        inventory(&root)? == *files,
        "demos modified the installed package"
    );
    Ok(
        json!({"ok":true,"case":"T18","empty_workdir":true,"env_clear":true,"temporary_home":true,
        "commands":client.commands,"helmet":helmet,"chest":chest}),
    )
}

fn publish(out: &Path, file: &str, archive: &[u8], checksum: &str) -> Result<()> {
    use ronin_forge::storage::{self, StageDir};
    let sum_name = format!("{file}.blake3");
    let entries = [(sum_name.as_str(), checksum.as_bytes()), (file, archive)];
    if !out.try_exists()? {
        let stage = StageDir::new(out)?;
        for (name, data) in entries {
            storage::publish(&stage.path().join(name), data, false)?;
        }
        return stage.commit();
    }
    // A release directory can hold other platform builds. Preflight the pair
    // together. Never overwrite an earlier release or remove unrelated files.
    ensure!(
        out.symlink_metadata()?.is_dir(),
        "expected an output directory"
    );
    let mut missing = vec![];
    for (name, bytes) in entries {
        let path = out.join(name);
        match path.symlink_metadata() {
            Ok(meta) => ensure!(
                meta.is_file() && digest(&path)? == ronin_forge::hash(bytes),
                "release already exists with different content: {}",
                path.display()
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => missing.push((path, bytes)),
            Err(e) => return Err(e.into()),
        }
    }
    for (path, bytes) in missing {
        storage::publish(&path, bytes, false)?;
    }
    Ok(())
}

pub fn run(smoke: bool, args: &[String]) -> Result<()> {
    let opt =
        Options::try_parse_from(std::iter::once("package").chain(args.iter().map(String::as_str)))?;
    ensure!(
        !smoke || opt.out.is_none(),
        "package-smoke uses temporary storage"
    );
    let out = opt.out.unwrap_or_else(|| PathBuf::from("dist"));
    let platform = format!("{OS}-{ARCH}");
    let name = format!("ronin-forge-{VERSION}-{platform}");
    let filename = format!("{name}.tar.gz");
    let temp = tempfile::tempdir()?;
    let base = temp.path().canonicalize()?;
    let binary = executable()?;
    let inventory = stage(&base.join(&name), &binary)?;
    let path = base.join(&filename);
    archive(&base, &name, &inventory, &path)?;
    let hash = digest(&path)?;
    let result = smoke_test(&path, &name, &inventory)?;
    let size = fs::metadata(&path)?.len();
    if !smoke {
        let bytes = fs::read(&path)?;
        ensure!(
            ronin_forge::hash(&bytes) == hash,
            "archive changed during validation"
        );
        publish(&out, &filename, &bytes, &format!("{hash}  {filename}\n"))?;
    }
    let entry = format!("bin/ronin-forge{EXE_SUFFIX}");
    let summary = json!({
        "ok":true,"version":VERSION,"platform":platform,"name":name,"offline_build":true,
        "archive":(!smoke).then(||out.join(&filename)),
        "checksum":(!smoke).then(||out.join(format!("{filename}.blake3"))),
        "blake3":hash,"bytes":size,"files":inventory.len(),
        "executable_blake3":inventory[&entry],"inventory_blake3":inventory[SUMS],"smoke":result
    });
    println!("{}", serde_json::to_string_pretty(&summary)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tar_round_trip_rejects_an_unexpected_file_or_digest() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let base = temp.path().canonicalize()?;
        let name = "ronin-forge-local";
        let root = base.join(name);
        write_file(&root.join("docs/guide with spaces.md"), b"guide", false)?;
        write_file(&root.join("bin/forge"), b"binary", true)?;
        let mut files = inventory(&root)?;
        let sums = checksums(&files);
        ensure!(
            sums.starts_with(&format!("{}  bin/forge\n", ronin_forge::hash(b"binary"))),
            "sorted checksum lines"
        );
        let tar = base.join("sample.tar.gz");
        archive(&base, name, &files, &tar)?;
        let installed = extract(&tar, &base.join("good"), name, &files)?;
        fs::write(installed.join("other"), b"x")?;
        assert_ne!(inventory(&installed)?, files);
        files.insert("bin/forge".into(), "wrong".into());
        assert!(extract(&tar, &base.join("bad"), name, &files).is_err());
        Ok(())
    }

    #[test]
    fn local_release_cannot_replace_a_different_build() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let target = dir.path().join("dist");
        publish(&target, "test.tar.gz", b"ok", "a")?;
        publish(&target, "test.tar.gz", b"ok", "a")?;
        assert!(publish(&target, "test.tar.gz", b"new", "b").is_err());
        assert_eq!(fs::read(target.join("test.tar.gz"))?, b"ok");
        assert_eq!(fs::read(target.join("test.tar.gz.blake3"))?, b"a");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_links_are_not_archived() -> Result<()> {
        let dir = tempfile::tempdir()?;
        std::os::unix::fs::symlink("../private", dir.path().join("public"))?;
        assert!(inventory(dir.path()).is_err());
        Ok(())
    }
}
