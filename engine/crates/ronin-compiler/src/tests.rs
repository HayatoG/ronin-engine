use super::*;
use std::fs;
use tempfile::{TempDir, tempdir};

const SDK: &str = r#"
export interface Game { tick(x: number): number }
export function defineGame(game: Game): Game { return game; }
"#;
const MAIN: &str = r#"
import {defineGame} from "@ronin/sdk";
import {twice} from "./rules/step";
export default defineGame({tick: value => twice(value)});
"#;

fn project() -> Result<TempDir> {
    let root = tempdir()?;
    let src = root.path().join("src");
    fs::create_dir_all(src.join("rules"))?;
    fs::write(src.join("main.ts"), MAIN)?;
    fs::write(src.join("coefficient.ts"), "export const factor = 2;")?;
    fs::write(
        src.join("rules/step.ts"),
        r#"
        import { factor } from "../coefficient.ts";
        export const twice = (x: number) => x * factor;
    "#,
    )?;
    fs::write(src.join("main.rs"), "fn main() {}")?;
    fs::write(
        root.path().join("tsconfig.json"),
        r#"{"extends":"./not-approved"}"#,
    )?;
    fs::write(
        src.join("package.json"),
        r#"{"scripts":{"install":"exit 1"}}"#,
    )?;
    Ok(root)
}

#[test]
fn private_snapshot_is_local_bounded_and_independent() -> Result<()> {
    let root = project()?;
    let stage = Stage::new(Some((root.path(), "src/main.ts")), SDK)?;
    assert_eq!(stage.sources.len(), 4);
    assert!(stage.sources.contains("src/rules/step.ts"));
    assert!(!stage.dir.path().join("src/main.rs").exists());
    assert!(!stage.dir.path().join("src/package.json").exists());
    fs::write(root.path().join("src/main.ts"), "changed")?;
    assert_eq!(
        fs::read_to_string(stage.dir.path().join("src/main.ts"))?,
        MAIN
    );
    let path = stage.dir.path().to_path_buf();
    drop(stage);
    assert!(!path.exists());
    fs::File::create(root.path().join("src/huge.ts"))?.set_len((1 << 20) + 1)?;
    assert!(Stage::new(Some((root.path(), "src/main.ts")), SDK).is_err());
    Ok(())
}

#[test]
fn invalid_paths_and_ambient_modules_are_rejected_before_invoking_node() -> Result<()> {
    let root = project()?;
    for entry in [
        "src/main.js",
        "src/../../bad.ts",
        "/src/main.ts",
        r"src\a.ts",
        "src//main.ts",
        "src/node_modules/dep/main.ts",
        "src/fake.d.ts",
        "main.ts",
        "src/missing.ts",
    ] {
        assert!(
            Stage::new(Some((root.path(), entry)), SDK).is_err(),
            "{entry}"
        );
    }
    fs::write(
        root.path().join("src/extra.d.ts"),
        "declare const bypass: any;",
    )?;
    assert!(Stage::new(Some((root.path(), "src/main.ts")), SDK).is_err());
    Ok(())
}

#[cfg(unix)]
#[test]
fn never_copy_linked_files_or_directories() -> Result<()> {
    use std::os::unix::fs::symlink;
    let root = project()?;
    let link = root.path().join("src/alias.ts");
    for target in ["main.ts", "rules", "../outside"] {
        symlink(target, &link)?;
        assert!(Stage::new(Some((root.path(), "src/main.ts")), SDK).is_err());
        fs::remove_file(&link)?;
    }
    Ok(())
}

#[test]
#[ignore = "run npm ci --ignore-scripts in engine/tools/ts, then cargo test -p ronin-compiler -- --ignored"]
fn real_iife_source_map_declaration_and_strict_diagnostics() -> Result<()> {
    let root = project()?;
    let out = compile(root.path(), "src/main.ts", SDK)?;
    assert!(out.js.contains("var Ronin = (() => {"));
    assert!(!out.js.contains("sourceMappingURL"));
    let map: Value = serde_json::from_str(&out.map)?;
    for name in [
        "sdk.ts",
        "src/main.ts",
        "src/coefficient.ts",
        "src/rules/step.ts",
    ] {
        assert!(
            map["sources"].as_array().unwrap().iter().any(|v| v == name),
            "{name}"
        );
    }
    assert_eq!(compile(project()?.path(), "src/main.ts", SDK)?, out);
    assert!(!root.path().join("game.js").exists());
    assert_eq!(fs::read_to_string(root.path().join("src/main.ts"))?, MAIN);
    let dts = declarations(SDK)?;
    assert!(dts.contains("export declare function defineGame(game: Game): Game;"));
    assert!(dts.contains("export interface Game"));
    fs::write(
        root.path().join("src/main.ts"),
        "export const broken = x => x;",
    )?;
    let error = compile(root.path(), "src/main.ts", SDK)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("E_TYPESCRIPT") && error.contains("src/main.ts") && error.contains("TS7006"),
        "{error}"
    );
    Ok(())
}

#[test]
#[ignore = "run npm ci --ignore-scripts in engine/tools/ts, then cargo test -p ronin-compiler -- --ignored"]
fn reject_import_escape_and_suppression_before_type_checking() -> Result<()> {
    let root = project()?;
    for src in [
        "import data from 'node:fs';",
        "import 'third-party';",
        r"export { anything } from '\u002e\u002e/outside';",
        "import type { A } from '../../outside';",
        "type A = import('/outside').A;",
        "import('./rules/step');",
        "import File = require('fs');",
        "declare const require: any; require('os');",
        "/// <reference path='../../external.ts' />",
        "// @ts-nocheck\nbad();",
        "// @ts-ignore\nbad();",
    ] {
        fs::write(root.path().join("src/rules/step.ts"), src)?;
        let err = compile(root.path(), "src/main.ts", SDK)
            .unwrap_err()
            .to_string();
        assert!(err.contains("E_IMPORT: src/rules/step.ts"), "{src}: {err}");
    }
    Ok(())
}
