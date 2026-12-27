//! Execute the published quickstarts with the supplied binaries, outside the SDK.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{collections::BTreeSet, env, fs, path::Path, process::Command};

const HUMAN: &str = include_str!("../../docs/quickstart.md");
const AGENT: &str = include_str!("../../docs/agent-start.md");
const CLI: &str = include_str!("../../docs/cli.md");

struct Guides<'a> {
    bin: &'a Path,
    work: &'a Path,
}

impl Guides<'_> {
    fn program(&self, executable: &str, cwd: &Path) -> Command {
        let mut cmd = Command::new(self.bin.join(executable));
        cmd.current_dir(cwd)
            .env_clear()
            .env("HOME", self.work.join("home"))
            .env("TMPDIR", self.work.join("tmp"))
            .env("PATH", env::var_os("PATH").unwrap_or_default());
        cmd
    }

    // Only launch explicit test cases. Markdown is data, never executed by a shell.
    fn run(&self, project: &str, line: &str, expected: i32) -> Result<Value> {
        ensure!(
            HUMAN.lines().chain(AGENT.lines()).any(|cmd| cmd == line),
            "E_DOCS: missing {line}"
        );
        let args = line.strip_prefix("ronin ").context("E_DOCS: command")?;
        self.exec(project, args, expected)
    }

    fn exec(&self, project: &str, args: &str, expected: i32) -> Result<Value> {
        let out = self
            .program("ronin", &self.work.join(project))
            .args(args.split_ascii_whitespace())
            .output()?;
        let response: Value = serde_json::from_slice(&out.stdout)
            .with_context(|| format!("E_DOCS: {args} {}", String::from_utf8_lossy(&out.stderr)))?;
        ensure!(
            out.status.code() == Some(expected) && response["ok"] == (expected == 0),
            "E_DOCS: {args}, {} {}",
            out.status,
            response["diagnostics"]
        );
        Ok(response)
    }

    fn coverage(&self, capabilities: &Value) -> Result<Value> {
        let mut stack = vec!["ronin".to_owned(), "ronin-player".to_owned()];
        let mut commands = BTreeSet::new();
        let mut flags = BTreeSet::new();
        while let Some(name) = stack.pop() {
            ensure!(CLI.contains(&format!("`{name}`")), "E_DOCS: missing {name}");
            let mut words = name.split_ascii_whitespace();
            let executable = words.next().context("E_DOCS: executable")?;
            let out = self
                .program(executable, self.work)
                .args(words)
                .arg("--help")
                .output()?;
            ensure!(out.status.success(), "E_DOCS: {name} --help");
            let help = String::from_utf8(out.stdout)?;
            if let Some((_, children)) = help.split_once("Commands:\n") {
                for row in children.lines().take_while(|s| !s.trim().is_empty()) {
                    let child = row
                        .split_whitespace()
                        .next()
                        .context("E_DOCS: subcommand")?;
                    if child != "help" {
                        let subcommand = format!("{name} {child}");
                        stack.push(subcommand.clone());
                        commands.insert(subcommand);
                    }
                }
            }
            for row in help.lines().map(str::trim).filter(|s| s.starts_with('-')) {
                if let Some(flag) = row.split_whitespace().find(|s| s.starts_with("--")) {
                    flags.insert(flag.to_owned());
                }
            }
        }
        for command in capabilities["result"]["commands"]
            .as_array()
            .context("E_DOCS: capabilities")?
        {
            let cmd = command.as_str().context("E_DOCS: command name")?;
            ensure!(
                commands.contains(&format!("ronin {cmd}")),
                "E_DOCS: no help for {cmd}"
            );
        }
        let options: BTreeSet<_> = CLI
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .filter(|s| s.starts_with("--") && *s != "---")
            .map(str::to_owned)
            .collect();
        ensure!(
            flags == options,
            "E_DOCS: missing {:?}, unknown {:?}",
            flags.difference(&options).collect::<Vec<_>>(),
            options.difference(&flags).collect::<Vec<_>>()
        );
        // Validate the hardware and packaging examples without opening a window,
        // allocating a GPU or duplicating the distribution smoke test.
        let mut syntax_only = 0;
        for line in HUMAN.lines().chain(AGENT.lines()) {
            if matches!(line, "ronin play")
                || line.starts_with("ronin capture ")
                || line.starts_with("ronin build ")
            {
                let out = self
                    .program("ronin", self.work)
                    .args(line.split_ascii_whitespace().skip(1))
                    .arg("--help")
                    .output()?;
                ensure!(out.status.success(), "E_DOCS: syntax {line}");
                syntax_only += 1;
            }
        }
        ensure!(
            syntax_only >= 4,
            "E_DOCS: missing graphical or package example"
        );
        Ok(
            json!({"commands_including_subcommands":commands.len(),"long_options":flags.len(),"syntax_only":syntax_only}),
        )
    }

    fn edit(&self, check: &Value, narrow: &Value, blocked: &Value) -> Result<Value> {
        let example = AGENT
            .split("```json")
            .nth(1)
            .and_then(|s| s.split("```").next())
            .context("E_DOCS: example batch")?;
        let mut batch: Value = serde_json::from_str(example)?;
        batch["project_id"] = check["result"]["project_id"].clone();
        batch["expected_revision"] = narrow["result"]["revision"].clone();
        batch["operations"][0]["expected_asset_revision"] =
            narrow["result"]["asset_revision"].clone();
        let fixes = self.work.join("shrine/tests/fixes");
        fs::create_dir_all(&fixes)?;
        fs::write(fixes.join("widen-door.json"), serde_json::to_vec(&batch)?)?;
        let plan = self.run(
            "shrine",
            "ronin plan --batch tests/fixes/widen-door.json --json",
            0,
        )?;
        let inspect = || self.run("shrine", "ronin forge inspect --asset narrow --json", 0);
        ensure!(
            inspect()?["revision"] == check["revision"],
            "E_DOCS: plan mutated project"
        );
        let applied = self.run(
            "shrine",
            "ronin apply --batch tests/fixes/widen-door.json --json",
            0,
        )?;
        ensure!(
            plan["result"]["changed"] == applied["result"]["changed"]
                && plan["result"]["proposed_revision"] == applied["revision"]
                && inspect()?["result"]["parameters"]["clear_width_m"] == 0.9,
            "E_DOCS: unexpected changes"
        );
        let test = "ronin test --scenario narrow_gate --headless --json";
        let modified = self.run("shrine", test, 4)?;
        ensure!(
            modified["code"] == "E_ASSERTION"
                && modified["result"]["final"]["flags"]["victory"] == true
                && modified["result"]["measurements"]["passage_blocked"] == false
                && modified["result"]["input_hash"] == blocked["result"]["input_hash"],
            "E_DOCS: negative control"
        );
        let rev = applied["revision"].as_str().context("E_DOCS: revision")?;
        let undo = "ronin undo --request-id trial-undo-01 --expected-revision REV_APLICADA --json";
        ensure!(AGENT.contains(undo), "E_DOCS: undo");
        self.exec("shrine", &undo[6..].replace("REV_APLICADA", rev), 0)?;
        let restored = self.run("shrine", test, 0)?;
        ensure!(
            inspect()?["result"]["parameters"]["clear_width_m"] == 0.65
                && restored["result"]["measurements"] == blocked["result"]["measurements"],
            "E_DOCS: undo"
        );
        Ok(json!({"plan_matched_apply":true,"negative_control":modified["code"],"restored":true}))
    }
}

pub fn verify(bin: &Path) -> Result<Value> {
    let dir = tempfile::Builder::new()
        .prefix("Ronin guias 雪 ")
        .tempdir()?;
    let work = dir.path();
    for folder in ["home", "tmp"] {
        fs::create_dir(work.join(folder))?;
    }
    let bin = bin.canonicalize()?;
    let g = Guides { bin: &bin, work };
    let cap = g.run("", "ronin capabilities --json", 0)?;
    let coverage = g.coverage(&cap)?;
    ensure!(
        cap["result"]["templates"]
            .as_array()
            .is_some_and(|values| values.iter().any(|v| v == "third-person")),
        "E_DOCS: template unavailable"
    );
    g.run("", "ronin new prototype --template third-person --json", 0)?;
    g.run("prototype", "ronin check --json", 0)?;
    g.run(
        "prototype",
        "ronin inspect --scene main --entity player --json",
        0,
    )?;
    let walk = g.run(
        "prototype",
        "ronin test --scenario walk --headless --json",
        0,
    )?;
    ensure!(
        walk["result"]["final"]["tick"] == 65 && walk["result"]["final"]["grounded"] == true,
        "E_DOCS: walk"
    );
    g.run("", "ronin schema batch --json", 0)?;
    g.run("", "ronin example copy shrine --out shrine --json", 0)?;
    let shrine = |s: &str| g.run("shrine", s, 0);
    let check = shrine("ronin check --json")?;
    shrine("ronin inspect --scene courtyard --entity reward_chest --json")?;
    shrine("ronin test --scenario locked_gate --json")?;
    let complete = shrine("ronin simulate --scenario complete_run --seed 48291 --headless --json")?;
    let blocked = shrine("ronin test --scenario narrow_gate --headless --json")?;
    let measurements = &blocked["result"]["measurements"];
    ensure!(
        complete["result"]["final"]["flags"]["victory"] == true
            && blocked["result"]["input_hash"] == complete["result"]["input_hash"]
            && measurements["passage_blocked"] == true
            && measurements["first_gate_contact"]["tick"] == 137,
        "E_DOCS: gameplay controls"
    );
    shrine("ronin forge inspect --asset gate_frame --json")?;
    let narrow = shrine("ronin forge inspect --asset narrow --json")?;
    let play = shrine(
        "ronin play --scenario complete_run --headless --expect-victory --record .ronin/runs/play.replay.json --mark-at 184 --json",
    )?;
    let replay = shrine("ronin replay .ronin/runs/play.replay.json --seek 184 --context 2 --json")?;
    let observe = shrine(
        "ronin observe --scenario complete_run --tick 184 --camera isometric --entity reward_chest --json",
    )?;
    let frames = &replay["result"]["context"]["frames"];
    ensure!(
        play["result"]["game"]["tick"] == 360
            && frames[0]["tick"] == 182
            && frames[2]["tick"] == 184
            && observe["result"]["tick"] == 184,
        "E_DOCS: timeline"
    );
    let edit = g.edit(&check, &narrow, &blocked)?;
    Ok(
        json!({"ok":true,"reference":coverage,"walk":65,"complete_run":complete["result"]["final"]["digest"],
        "first_contact":measurements["first_gate_contact"],"input_hash":blocked["result"]["input_hash"],"replay_tick":184,"edit":edit}),
    )
}
