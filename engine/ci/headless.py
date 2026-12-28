"""Run the same Engine checks locally and in Actions. No display or device."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time


ENGINE = Path(__file__).resolve().parents[1]
PREPARE = [
    ("rust", "rustc --version --verbose"),
    ("cargo", "cargo --version"),
    ("node", "node --version"),
    ("npm", "npm --version"),
    ("fetch", "cargo fetch --locked"),
    ("npm-ci", "npm ci --prefix tools/ts --include=optional --ignore-scripts --no-audit --no-fund"),
]
# The engine/.cargo alias runs xtask with --locked. Never enable ignored
# workspace tests: only the compiler and SDK need their opt-in TypeScript tests.
SUITES = {
    "cpu": [
        ("fmt", "cargo fmt --all -- --check"),
        ("check", "cargo check --workspace --locked"),
        ("clippy", "cargo clippy --workspace --all-targets --locked -- -D warnings"),
        ("verify-forge", "cargo xtask verify-forge"),
        ("rust-tests", "cargo test --workspace --locked"),
        ("sim", "cargo test --locked -p ronin-sim --no-default-features"),
        ("typescript", "node tools/ts/node_modules/typescript/bin/tsc --strict --noEmit -p examples/lanterns"),
        ("compiler-sdk", "cargo test --locked -p ronin-compiler -p ronin-sdk --lib -- --ignored"),
        ("test-script", "cargo xtask test-script"),
        ("host-binaries", "cargo build --locked -p ronin-cli -p ronin-player"),
        ("state-machines", "python3 -B ci/states.py"),
        ("verify-swap", "cargo xtask verify-swap"),
        ("test-headless", "cargo xtask test-headless"),
        ("test-spatial", "cargo xtask test-spatial"),
        ("test-qa", "cargo xtask test-qa"),
        ("test-replay", "cargo xtask test-replay"),
    ],
    "protocol": [
        ("cli", "cargo test --locked -p ronin-cli --bin ronin"),
        ("verify-schemas", "cargo xtask verify-schemas"),
        ("test-agent", "cargo xtask test-agent"),
    ],
}


def main(suite):
    os.chdir(ENGINE)
    # Cargo and the xtasks must look for binaries in the same place. Allow
    # a separate build volume without moving the small reports out of CI.
    os.environ.setdefault("CARGO_TARGET_DIR", str(ENGINE / "target"))
    os.environ.setdefault("RUST_TEST_THREADS", "1")
    os.environ.update(
        CARGO_TERM_COLOR="never",
        RONIN_TS_TOOLS=str(ENGINE / "tools/ts"),
        RONIN_AGENT_GPU="0",
        RONIN_OBSERVE_GPU="0",
        RONIN_PROFILE_GPU="0",
        RONIN_REPLAY_GPU="0",
        RONIN_SAVE_EVIDENCE="0",
    )
    # Let Cargo create its own target directory with CACHEDIR.TAG.
    Path("out/ci").mkdir(parents=True, exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix=suite + "-", dir="out/ci"))
    print(f"Engine / {suite} — {out}", flush=True)
    steps = [
        {"name": name, "command": cmd, "status": "not_run"}
        for name, cmd in PREPARE + SUITES[suite]
    ]
    report = {
        "suite": suite,
        "revision": os.environ.get("GITHUB_SHA"),
        "status": "running",
        "steps": steps,
        "not_run": ["GPU / display", "audio / gamepad devices", "packaging"],
    }
    path = out / "report.json"
    for step in steps:
        name, command = step["name"], step["command"]
        log = out / f"{name}.log"
        step.update(status="running", log=log.name)
        path.write_text(json.dumps(report, indent=2) + "\n")
        print(f"[{name}] {command}", flush=True)
        start = time.monotonic()
        with log.open("wb") as stream:
            try:
                code = subprocess.run(command.split(), stdout=stream, stderr=subprocess.STDOUT).returncode
            except OSError as error:
                stream.write(str(error).encode())
                code = 1
        step.update(status="passed" if code == 0 else "failed", exit_code=code,
                    seconds=round(time.monotonic() - start, 2))
        if code:
            print(log.read_text(errors="replace")[-4000:])
            print(f"Failed at {name} (exit {code}). See {log}")
            break
        if name == "fetch":
            os.environ["CARGO_NET_OFFLINE"] = "true"

    report["status"] = "failed" if code else "passed"
    path.write_text(json.dumps(report, indent=2) + "\n")
    lines = [
        f"### Engine / {suite} — {report['status']}",
        "",
        "| Step | Result | Seconds |",
        "| --- | --- | ---: |",
        *(f"| {s['name']} | {s['status']} | {s.get('seconds', '')} |" for s in steps),
        "",
        "Not run — " + ", ".join(report["not_run"]),
    ]
    summary = "\n".join(lines) + "\n"
    print(summary)
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as target:
            target.write(summary)
    return code


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("suite", choices=SUITES)
    raise SystemExit(main(parser.parse_args().suite))
