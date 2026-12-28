//! Assemble a local authoring kit independently of the distributable games.
//! Input names are allowlisted. Never copy a whole workspace or node_modules.
use anyhow::{Context, Result, ensure};
use ronin_project::read_local;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

const LIMIT: u64 = 256 << 20;
const SCHEMAS: &[&str] = &[
    "assets",
    "batch",
    "distribution",
    "input",
    "job",
    "prefab",
    "project",
    "replay",
    "scenario",
    "scene",
    "sdk",
    "tools",
];
const HOST: &str = "aarch64-apple-darwin";

fn schema_path(name: &str) -> String {
    let version = if name == "sdk" {
        ronin_project::SDK_MAJOR
    } else {
        1
    };
    format!("schemas/{name}.v{version}.json")
}

fn engine() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}
fn hash(data: &[u8]) -> String {
    blake3::hash(data).to_hex().to_string()
}
fn read_json(root: &Path, name: &str) -> Result<Value> {
    serde_json::from_slice(&read_local(root, name, 8 << 20)?)
        .with_context(|| format!("E_SDK: malformed {name}"))
}

// Supplement the input allowlist with a scan of the actual shipped bytes,
// including compiled binary strings and generated source maps. Never echo a
// potentially sensitive match in diagnostics.
fn privacy(path: &str, data: &[u8]) -> Result<()> {
    let text = String::from_utf8_lossy(data);
    let markers = [
        "/Users/",
        "/Volumes/",
        "/private/var/folders/",
        "/private/tmp/",
        "C:\\Users\\",
        "PRIVATE KEY-----",
        "github_pat_",
        "ghp_",
        "sk-proj-",
        "_authToken=",
        "AWS_SECRET_ACCESS_KEY=",
    ];
    ensure!(
        !markers.iter().any(|token| text.contains(token))
            && !text.contains(engine().to_string_lossy().as_ref()),
        "E_SDK_PRIVACY: local path or credential marker in {path}"
    );
    Ok(())
}

struct Kit<'a> {
    root: &'a Path,
    files: BTreeMap<String, Value>,
}
impl Kit<'_> {
    fn put(&mut self, path: &str, bytes: &[u8], executable: bool) -> Result<()> {
        ensure!(
            !bytes.is_empty()
                && path
                    .split('/')
                    .all(|s| !s.is_empty() && !s.starts_with('.') && s != "dist"),
            "E_SDK: invalid kit file {path}"
        );
        let dest = self.root.join(path);
        fs::create_dir_all(dest.parent().context("E_SDK: invalid parent")?)?;
        let mut file = fs::File::create_new(&dest)?;
        file.write_all(bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(if executable {
                0o755
            } else {
                0o644
            }))?;
        }
        self.files.insert(
            path.to_string(),
            json!({"path":path,"bytes":bytes.len(),"blake3":hash(bytes),"executable":executable}),
        );
        Ok(())
    }

    fn copy(&mut self, root: &Path, from: &str, to: &str) -> Result<()> {
        let data = read_local(root, from, LIMIT)?;
        let executable = matches!(to, "bin/ronin" | "bin/ronin-player")
            || to.ends_with("/bin/tsc")
            || to.ends_with("/bin/esbuild");
        if matches!(to, "bin/ronin" | "bin/ronin-player")
            || to.ends_with("darwin-arm64/bin/esbuild")
        {
            ensure!(
                data.starts_with(&[0xcf, 0xfa, 0xed, 0xfe, 12, 0, 0, 1]),
                "E_SDK: expected arm64 Mach-O at {from}"
            );
        }
        self.put(to, &data, executable)
    }

    fn include(&mut self, relative: &str) -> Result<()> {
        self.copy(engine(), relative, relative)
    }

    fn compiler(&mut self) -> Result<()> {
        for name in [
            "package.json",
            "package-lock.json",
            "tsconfig.json",
            "imports.cjs",
            "README.md",
        ] {
            self.include(&format!("tools/ts/{name}"))?;
        }
        let ts = self.root.join("tools/ts");
        let lock = read_json(&ts, "package-lock.json")?;
        let spec = read_json(&ts, "package.json")?;
        let modules = engine().join("tools/ts/node_modules");
        for (package, version) in [
            ("typescript", "5.9.3"),
            ("esbuild", "0.25.12"),
            ("@esbuild/darwin-arm64", "0.25.12"),
        ] {
            let name = format!("{package}/package.json");
            let actual = read_json(&modules, &name)?;
            ensure!(
                actual["name"] == package
                    && actual["version"] == version
                    && lock["packages"][format!("node_modules/{package}")]["version"] == version
                    && (package.starts_with('@') || spec["dependencies"][package] == version),
                "E_SDK: toolchain mismatch {package}"
            );
            self.include(&format!("tools/ts/node_modules/{name}"))?;
        }
        // Only the Node entrypoints and native backend used by the compiler.
        // An npm postinstall could replace the JS wrapper with a host binary.
        ensure!(
            read_local(&modules, "esbuild/bin/esbuild", 1 << 20)?
                .starts_with(b"#!/usr/bin/env node"),
            "E_SDK: rebuild local modules with npm ci --ignore-scripts"
        );
        for path in [
            "typescript/bin/tsc",
            "typescript/lib/tsc.js",
            "typescript/lib/_tsc.js",
            "typescript/lib/typescript.js",
            "typescript/lib/typescript.d.ts",
            "typescript/LICENSE.txt",
            "typescript/ThirdPartyNoticeText.txt",
            "esbuild/bin/esbuild",
            "esbuild/LICENSE.md",
            "esbuild/lib/main.js",
            "esbuild/lib/main.d.ts",
            "@esbuild/darwin-arm64/bin/esbuild",
        ] {
            self.include(&format!("tools/ts/node_modules/{path}"))?;
        }
        // Transitive standard libraries of lib.es2020.d.ts in TypeScript 5.9.3.
        for lib in "decorators decorators.legacy es5 es2015 es2015.collection es2015.core
            es2015.generator es2015.iterable es2015.promise es2015.proxy es2015.reflect es2015.symbol
            es2015.symbol.wellknown es2016 es2016.array.include es2016.intl es2017 es2017.arraybuffer
            es2017.date es2017.intl es2017.object es2017.sharedmemory es2017.string es2017.typedarrays
            es2018 es2018.asyncgenerator es2018.asynciterable es2018.intl es2018.promise es2018.regexp
            es2019 es2019.array es2019.intl es2019.object es2019.string es2019.symbol es2020
            es2020.bigint es2020.date es2020.intl es2020.number es2020.promise es2020.sharedmemory
            es2020.string es2020.symbol.wellknown".split_whitespace() {
            self.include(&format!("tools/ts/node_modules/typescript/lib/lib.{lib}.d.ts"))?;
        }
        Ok(())
    }

    fn example(&mut self, name: &str, extra: &[&str]) -> Result<()> {
        let prefix = format!("examples/{name}");
        let source = engine().join(&prefix);
        self.put(
            &format!("{prefix}/RONIN-LICENSES.txt"),
            ronin_templates::RONIN_LICENSES.as_bytes(),
            false,
        )?;
        let project = ronin_project::load(&source)?;
        for path in [
            "ronin.toml",
            "game-spec.md",
            "AGENTS.md",
            "assets/manifest.json",
            "input/actions.json",
            "src/main.ts",
            "scripts/game.json",
            "tests/complete_run.json",
        ]
        .iter()
        .chain(extra)
        {
            self.include(&format!("{prefix}/{path}"))?;
        }
        for (id, asset) in project.manifest {
            ensure!(
                asset.glb == format!("assets/runtime/{id}/model.glb")
                    && asset.manifest == format!("assets/runtime/{id}/model.ronin.json")
                    && ["forge.json", "glb"]
                        .iter()
                        .any(|suffix| asset.source == format!("assets/source/{id}.{suffix}")),
                "E_SDK: unexpected example asset layout {name}/{id}"
            );
            for path in [asset.glb, asset.source, asset.manifest] {
                self.include(&format!("{prefix}/{path}"))?;
            }
        }
        let installed = ronin_project::load(&self.root.join(prefix))?;
        ensure!(
            installed.revision == project.revision,
            "E_SDK: incomplete {name} example"
        );
        Ok(())
    }

    fn package(&mut self, bin: &Path) -> Result<Value> {
        for name in ["ronin", "ronin-player"] {
            self.copy(bin, name, &format!("bin/{name}"))?;
        }
        for package in ["player", "sdk"] {
            let name = format!("ronin-notices/{package}.txt");
            let notice = read_local(bin, &name, 16 << 20)?;
            ensure!(
                notice.starts_with(format!("RONIN | THIRD-PARTY NOTICES | {package}\n").as_bytes()),
                "E_SDK: wrong notices for {package}"
            );
            self.put(&format!("bin/{name}"), &notice, false)?;
            if package == "sdk" {
                self.put("THIRD_PARTY_NOTICES.txt", &notice, false)?;
            }
        }
        let repo = engine().parent().unwrap();
        for name in ["LICENSE-MIT", "LICENSE-APACHE", "LICENSE-STATUS.md"] {
            self.copy(repo, name, name)?;
        }
        self.put("docs/licenses.md", "# Avisos do kit local\n\nConsulte [a licença do Ronin](../LICENSE-STATUS.md), [as dependências da CLI](../THIRD_PARTY_NOTICES.txt), [as dependências do player](../bin/ronin-notices/player.txt), [a fonte Ubuntu](../Ubuntu-Font.txt), [TypeScript](../tools/ts/node_modules/typescript/LICENSE.txt), [os avisos do TypeScript](../tools/ts/node_modules/typescript/ThirdPartyNoticeText.txt), [esbuild](../tools/ts/node_modules/esbuild/LICENSE.md) e [componentes do esbuild](../notices/esbuild-runtime.txt). O [inventário](../manifest.json) identifica os arquivos desta instalação.\n".as_bytes(),false)?;
        self.copy(engine(), "notices/Ubuntu-Font.txt", "Ubuntu-Font.txt")?;
        self.include("notices/esbuild-runtime.txt")?;
        for name in [
            "kit",
            "agents",
            "agents-en",
            "making-games",
            "authoring",
            "reconcile",
            "observation",
            "replay",
            "jobs",
            "profiling",
            "adr/0005-scripting",
            "package",
            "package-test",
            "adr/0007-release",
            "quickstart",
            "agent-start",
            "cli",
            "dependencies",
            "migrations",
            "limitations",
        ] {
            self.include(&format!("docs/{name}.md"))?;
        }
        self.put(
            "README.md",
            r#"# Ronin SDK para macOS arm64

- [Crie um jogo em cinco minutos](docs/quickstart.md) ou siga o [guia para agentes](docs/agent-start.md).
- [Instale o kit e copie os exemplos](docs/kit.md).
- Consulte os [comandos](docs/cli.md), a [API TypeScript](sdk/README.md) e os [schemas](schemas/).
- [Gere uma pasta independente do jogo](docs/package.md).
- Confira [limitações](docs/limitations.md), [migrações](docs/migrations.md), [dependências](docs/dependencies.md) e [licenças](docs/licenses.md).
"#.as_bytes(),
            false,
        )?;
        for (file, source) in [
            ("index.ts", ronin_sdk::SDK),
            ("example.ts", ronin_sdk::EXAMPLE),
            ("sdk.d.ts", ronin_sdk::DECLARATIONS),
            ("README.md", ronin_sdk::GUIDE),
        ] {
            self.put(&format!("sdk/{file}"), source.as_bytes(), false)?;
        }
        self.include("schemas/sdk.v1.json")?;
        for name in SCHEMAS {
            let file = schema_path(name);
            ensure!(
                read_json(engine(), &file)?["$schema"].is_string(),
                "E_SDK: invalid schema {file}"
            );
            self.include(&file)?;
        }
        for name in [
            "bake",
            "edit",
            "forge",
            "manifest",
            "recipe-edit",
            "recipe",
            "region",
            "report",
        ] {
            self.copy(
                repo,
                &format!("schemas/{name}.v1.json"),
                &format!("schemas/forge/{name}.v1.json"),
            )?;
        }
        self.include("xtask/src/package_smoke/offline.sb")?;
        self.compiler()?;
        self.example(
            "courtyard",
            &[
                "migrations/save-v1.json",
                "scenes/courtyard.scene.json",
                "scenes/locked_gate.scene.json",
                "scenes/narrow_gate.scene.json",
                "prefabs/chest.prefab.json",
                "prefabs/chest_oak.prefab.json",
                "prefabs/wall.prefab.json",
                "tests/locked_gate.json",
                "tests/narrow_gate.json",
            ],
        )?;
        self.example(
            "lanterns",
            &[
                "scenes/main.scene.json",
                "prefabs/vigia.prefab.json",
                "sdk.d.ts",
                "tsconfig.json",
                "tests/negative.json",
                "tests/walk.json",
            ],
        )?;
        let count = self.files.len();
        let manifest = json!({"schema_version":1,"product":"RoninSDK","version":env!("CARGO_PKG_VERSION"),"target":HOST,
            "node":"host","typescript":"5.9.3","esbuild":"0.25.12","forge_asset_version":ronin_forge_bridge::ASSET_VERSION,
            "files":self.files.values().collect::<Vec<_>>()});
        let mut data = serde_json::to_vec_pretty(&manifest)?;
        data.push(b'\n');
        self.put("manifest.json", &data, false)?;
        let seal = hash(&data);
        self.put(
            "checksums.blake3",
            format!("{seal}  manifest.json\n").as_bytes(),
            false,
        )?;
        audit(self.root)?;
        Ok(
            json!({"ok":true,"target":HOST,"files":count,"manifest_blake3":seal,"version":env!("CARGO_PKG_VERSION")}),
        )
    }
}

pub(crate) fn audit(dir: &Path) -> Result<()> {
    ensure!(
        fs::symlink_metadata(dir)?.is_dir(),
        "E_SDK_INTEGRITY: invalid SDK root"
    );
    let data = read_local(dir, "manifest.json", 8 << 20)?;
    ensure!(
        read_local(dir, "checksums.blake3", 1024)?
            == format!("{}  manifest.json\n", hash(&data)).as_bytes(),
        "E_SDK_INTEGRITY: manifest hash"
    );
    let manifest: Value = serde_json::from_slice(&data)?;
    ensure!(
        manifest["schema_version"] == 1
            && manifest["product"] == "RoninSDK"
            && manifest["version"] == env!("CARGO_PKG_VERSION")
            && manifest["target"] == HOST,
        "E_SDK_INTEGRITY: invalid identity"
    );
    let mut allowed = BTreeSet::new();
    for row in manifest["files"]
        .as_array()
        .context("E_SDK_INTEGRITY: missing files")?
    {
        let name = row["path"].as_str().context("E_SDK_INTEGRITY: filename")?;
        ensure!(
            name.split('/')
                .all(|s| !s.is_empty() && !s.starts_with('.') && s != "dist"),
            "E_SDK_INTEGRITY: forbidden file"
        );
        let contents = read_local(dir, name, LIMIT)?;
        privacy(name, &contents)?;
        ensure!(
            row["bytes"] == contents.len()
                && row["blake3"] == hash(&contents)
                && allowed.insert(name),
            "E_SDK_INTEGRITY: {name}"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let flags = fs::metadata(dir.join(name))?.permissions().mode();
            ensure!(
                row["executable"] == (flags & 0o111 != 0),
                "E_SDK_INTEGRITY: file mode {name}"
            );
        }
    }
    for required in [
        "bin/ronin",
        "bin/ronin-player",
        "bin/ronin-notices/player.txt",
        "bin/ronin-notices/sdk.txt",
        "README.md",
        "LICENSE-MIT",
        "LICENSE-APACHE",
        "LICENSE-STATUS.md",
        "THIRD_PARTY_NOTICES.txt",
        "Ubuntu-Font.txt",
        "docs/licenses.md",
        "docs/quickstart.md",
        "docs/agent-start.md",
        "docs/cli.md",
        "docs/limitations.md",
        "docs/migrations.md",
        "docs/dependencies.md",
        "docs/adr/0007-release.md",
        "sdk/index.ts",
        "schemas/distribution.v1.json",
        "schemas/sdk.v1.json",
        "schemas/sdk.v2.json",
        "examples/courtyard/ronin.toml",
        "examples/lanterns/ronin.toml",
        "examples/courtyard/RONIN-LICENSES.txt",
        "examples/lanterns/RONIN-LICENSES.txt",
        "notices/esbuild-runtime.txt",
        "tools/ts/node_modules/typescript/ThirdPartyNoticeText.txt",
        "tools/ts/node_modules/typescript/LICENSE.txt",
        "tools/ts/node_modules/esbuild/LICENSE.md",
    ] {
        ensure!(
            allowed.contains(required),
            "E_SDK_INTEGRITY: missing {required}"
        );
    }
    let mut pending = vec![dir.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(folder)? {
            let item = entry?;
            let path = item.path();
            let relative = path
                .strip_prefix(dir)?
                .to_str()
                .context("E_SDK_INTEGRITY: name")?;
            if item.file_type()?.is_dir() {
                let prefix = format!("{relative}/");
                ensure!(
                    allowed.iter().any(|p| p.starts_with(&prefix)),
                    "E_SDK_INTEGRITY: unexpected directory {relative}"
                );
                pending.push(path);
            } else {
                ensure!(
                    item.file_type()?.is_file()
                        && (matches!(relative, "manifest.json" | "checksums.blake3")
                            || allowed.contains(relative)),
                    "E_SDK_INTEGRITY: unexpected file {relative}"
                );
            }
        }
    }
    Ok(())
}

pub fn stage(dir: &Path, bin: &Path) -> Result<Value> {
    ensure!(
        cfg!(all(target_os = "macos", target_arch = "aarch64")),
        "E_UNSUPPORTED: SDK target {HOST}"
    );
    let mut report = Value::Null;
    ronin_forge_bridge::source::install_project(dir, |root| {
        report = Kit {
            root,
            files: BTreeMap::new(),
        }
        .package(bin)?;
        Ok(())
    })?;
    Ok(report)
}

// No inherited developer environment, package manager or fallback to the
// source checkout. The only PATH entry is a link to the host Node runtime.
struct Installed<'a> {
    work: &'a Path,
    kit: PathBuf,
    source: PathBuf,
}

impl Installed<'_> {
    fn command(&self, root: &Path) -> Command {
        const POLICY: &str = r#"(version 1)
            (allow default)
            (deny network*)
            (deny file-read* file-write* (subpath (param "SOURCE")))
            (deny file-write* (subpath (param "SDK")))"#;
        let mut cmd = Command::new("/usr/bin/sandbox-exec");
        cmd.env_clear()
            .env("HOME", self.work.join("home"))
            .env("TMPDIR", self.work.join("tmp"))
            .env("PATH", self.work.join("host"))
            .current_dir(root)
            .arg("-D")
            .arg(format!("SOURCE={}", self.source.display()))
            .arg("-D")
            .arg(format!("SDK={}", self.kit.display()))
            .arg("-p")
            .arg(POLICY)
            .arg(self.kit.join("bin/ronin"));
        cmd
    }

    fn run(&self, root: &Path, args: &[&str]) -> Result<Value> {
        let output = self
            .command(root)
            .args(args)
            .arg("--json")
            .output()
            .with_context(|| format!("E_SDK: installed ronin {args:?}"))?;
        let data: Value = serde_json::from_slice(&output.stdout).with_context(|| {
            format!(
                "E_SDK: {args:?}, {}",
                String::from_utf8_lossy(&output.stderr)
            )
        })?;
        ensure!(
            output.status.success() && data["ok"] == true,
            "E_SDK: {args:?} {data}"
        );
        Ok(data)
    }

    fn mcp(&self, root: &Path) -> Result<usize> {
        let mut child = self
            .command(root)
            .args(["mcp", "--stdio", "--read-only"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let result = (|| -> Result<usize> {
            let mut input = child.stdin.take().context("E_MCP: stdin")?;
            let stdout = child.stdout.take().context("E_MCP: stdout")?;
            let (send, recv) = mpsc::sync_channel(8);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stdout);
                loop {
                    let mut buf = vec![];
                    let Ok(n) = reader.by_ref().take(2 << 20).read_until(b'\n', &mut buf) else {
                        break;
                    };
                    if n == 0 || n >= 2 << 20 || send.send(buf).is_err() {
                        break;
                    }
                }
            });
            let request = |id: u64,
                           method: &str,
                           params: Value,
                           input: &mut std::process::ChildStdin|
             -> Result<Value> {
                writeln!(
                    input,
                    "{}",
                    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
                )?;
                let timer = Instant::now();
                loop {
                    let bytes = recv
                        .recv_timeout(Duration::from_secs(30).saturating_sub(timer.elapsed()))
                        .context("E_SDK_MCP: missing response")?;
                    let message: Value = serde_json::from_slice(&bytes)?;
                    ensure!(message["jsonrpc"] == "2.0", "E_SDK_MCP: invalid protocol");
                    if message["method"]
                        .as_str()
                        .is_some_and(|s| s.starts_with("notifications/"))
                    {
                        continue;
                    }
                    ensure!(
                        message["id"] == id && message["result"].is_object(),
                        "E_SDK_MCP: {method} {message}"
                    );
                    return Ok(message["result"].clone());
                }
            };
            let init = request(
                1,
                "initialize",
                json!({"protocolVersion":"2025-11-25","capabilities":{},
                "clientInfo":{"name":"ronin-kit-smoke","version":"1"}}),
                &mut input,
            )?;
            ensure!(
                init["protocolVersion"] == "2025-11-25",
                "E_SDK_MCP: negotiation"
            );
            writeln!(
                input,
                "{}",
                json!({"jsonrpc":"2.0","method":"notifications/initialized"})
            )?;
            let list = request(2, "tools/list", json!({}), &mut input)?;
            let tools = list["tools"].as_array().context("E_SDK_MCP: no tools")?;
            for name in ["ronin_project", "ronin_forge", "ronin_check", "ronin_test"] {
                ensure!(
                    tools
                        .iter()
                        .any(|t| t["name"] == name && t["inputSchema"].is_object()),
                    "E_SDK_MCP: missing {name}"
                );
            }
            let check = request(
                3,
                "tools/call",
                json!({"name":"ronin_project","arguments":{"request_id":"kit-01"}}),
                &mut input,
            )?;
            ensure!(
                check["structuredContent"]["ok"] == true,
                "E_SDK_MCP: {check}"
            );
            drop(input);
            let timer = Instant::now();
            while child.try_wait()?.is_none() {
                ensure!(
                    timer.elapsed() < Duration::from_secs(5),
                    "E_SDK_MCP: shutdown"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(tools.len())
        })();
        if result.is_err() {
            let _ = child.kill();
        }
        let status = child.wait()?;
        let count = result?;
        ensure!(status.success(), "E_SDK_MCP: exit {status}");
        Ok(count)
    }

    fn unpack_example(&self, name: &str) -> Result<PathBuf> {
        let prefix = format!("examples/{name}/");
        let target = self.work.join(name);
        let manifest = read_json(&self.kit, "manifest.json")?;
        for row in manifest["files"].as_array().context("E_SDK: files")? {
            let path = row["path"].as_str().context("E_SDK: path")?;
            if let Some(relative) = path.strip_prefix(&prefix) {
                let dest = target.join(relative);
                fs::create_dir_all(dest.parent().context("E_SDK: example path")?)?;
                fs::write(dest, read_local(&self.kit, path, LIMIT)?)?;
            }
        }
        Ok(target)
    }
}

pub fn verify() -> Result<Value> {
    ensure!(
        cfg!(all(target_os = "macos", target_arch = "aarch64")),
        "E_UNSUPPORTED: SDK target {HOST}"
    );
    let bin = env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| "target".into())
        .join("release");
    let temp = tempfile::Builder::new()
        .prefix("Ronin instalação 雪 ")
        .tempdir_in("/private/tmp")?;
    let work = temp.path();
    let source = engine().parent().unwrap().canonicalize()?;
    ensure!(
        !work.canonicalize()?.starts_with(&source),
        "E_SDK: temp inside repository"
    );
    let kit = work.join("SDK de criação");
    let info = stage(&kit, &bin)?;
    let duplicate = work.join("segunda cópia");
    let again = stage(&duplicate, &bin)?;
    ensure!(again == info, "E_SDK: inventories are not reproducible");
    fs::write(duplicate.join("bin/ronin"), b"invalid")?;
    ensure!(audit(&duplicate).is_err(), "E_SDK: undetected tampering");
    for sub in ["home", "tmp", "host"] {
        fs::create_dir(work.join(sub))?;
    }
    let node = env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .map(|p| p.join("node"))
        .find(|n| n.is_file())
        .context("E_TYPESCRIPT_TOOLS: Node required for SDK smoke")?
        .canonicalize()?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(node, work.join("host/node"))?;
    let installed = Installed { work, kit, source };
    let caps = installed.run(work, &["capabilities"])?;
    ensure!(
        caps["result"]["version"] == env!("CARGO_PKG_VERSION"),
        "E_SDK: wrong CLI version"
    );
    for name in SCHEMAS {
        let actual = installed.run(work, &["schema", name])?;
        ensure!(
            actual["result"] == read_json(&installed.kit, &schema_path(name))?,
            "E_SDK: installed schema {name} differs"
        );
    }
    installed.run(work, &["new", "prototype", "--template", "third-person"])?;
    let project = work.join("prototype");
    let checked = installed.run(&project, &["check"])?;
    let walk = installed.run(&project, &["test", "--scenario", "walk", "--headless"])?;
    ensure!(
        walk["result"]["final"]["tick"] == 65 && walk["result"]["final"]["grounded"] == true,
        "E_SDK: walk did not run"
    );
    let tools = installed.mcp(&project)?;
    installed.run(work, &["example", "copy", "shrine", "--out", "santuario"])?;
    let shrine = work.join("santuario");
    installed.run(&shrine, &["check"])?;
    // The destination name changes the project ID, but the copied assets
    // must retain their exact identities even with an optimized CLI.
    ensure!(
        read_json(&shrine, "assets/manifest.json")?
            == read_json(&installed.kit, "examples/courtyard/assets/manifest.json")?,
        "E_SDK: example copy changed asset identity"
    );
    let forge = installed.run(&shrine, &["forge", "inspect", "--asset", "gate_frame"])?;
    ensure!(
        forge["result"]["asset_revision"].is_string(),
        "E_SDK: missing authoring bridge"
    );
    let mut digests = BTreeMap::new();
    for name in ["courtyard", "lanterns"] {
        let example = installed.unpack_example(name)?;
        installed.run(&example, &["compile"])?;
        installed.run(&example, &["check"])?;
        let complete = installed.run(
            &example,
            &["test", "--scenario", "complete_run", "--headless"],
        )?;
        let state = &complete["result"]["final"];
        ensure!(
            state["flags"]["victory"] == true,
            "E_SDK: example failed {name}"
        );
        digests.insert(name, state["digest"].clone());
    }
    let dist = project.join("dist");
    ensure!(
        fs::read_dir(&dist)?.next().is_none(),
        "E_SDK: template output not empty"
    );
    let build = installed.run(
        &project,
        &["build", "--target", "host", "--release", "--out", "dist"],
    )?;
    let game = read_local(&dist, "manifest.json", 8 << 20)?;
    ensure!(
        build["result"]["manifest_blake3"] == hash(&game)
            && read_local(&dist, "checksums.blake3", 1024)?
                == format!("{}  manifest.json\n", hash(&game)).as_bytes()
            && dist.join("ronin-player").is_file()
            && dist.join("Content").is_dir(),
        "E_SDK: incomplete host build"
    );
    audit(&installed.kit)?;
    Ok(
        json!({"ok":true,"sdk":info,"isolated":true,"network":false,"reproducible":true,"privacy_scan":true,
        "schemas":SCHEMAS.len(),"mcp_tools":tools,"examples":digests,"forge":forge["result"]["asset_revision"],
        "third_person":checked["revision"],"walk":walk["result"]["final"]["digest"],"build_blake3":hash(&game)}),
    )
}

#[test]
fn installed_schemas_match_the_public_commands() -> Result<()> {
    for name in ["sdk.v1", "sdk.v2"] {
        let disk = read_json(engine(), &format!("schemas/{name}.json"))?;
        ensure!(
            disk == ronin_agent::catalog::schema(name)?,
            "E_SDK: schema {name}"
        );
    }
    for name in SCHEMAS {
        let disk = read_json(engine(), &schema_path(name))?;
        ensure!(
            disk == ronin_agent::catalog::schema(name)?,
            "E_SDK: schema {name}"
        );
    }
    Ok(())
}
