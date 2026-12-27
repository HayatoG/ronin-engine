"""Recheck the archived E17 builds outside the checkout on macOS arm64.

Run after cargo xtask package. Requires Python 3.11+, Node and b3sum.
The supervisor extracts only archives whose BLAKE3 matches the release record.
The installed tools and players cannot access the repository or the network.
"""

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[2]
PROOF = ROOT / ".ronin/evidence/E17"
DIST = ROOT / "engine/dist"


def load(path):
    return json.loads(path.read_bytes())


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def verify(work):
    node = shutil.which("node")
    require(node, "Node is required for authoring")
    record = load(PROOF / "release.json")
    require(record == load(DIST / "release.json"), "unexpected release")
    kit = work / "RoninSDK"
    for name in ("Santuario", "Lanternas", "RoninSDK"):
        item = record["archives"][name]
        archive = DIST / item["file"]
        digest = subprocess.check_output(["b3sum", "--no-names", archive], text=True).strip()
        require(digest == item["blake3"], f"damaged archive {name}")
        subprocess.run(["tar", "-xzf", archive, "-C", work], check=True)
        manifest = work / name / "manifest.json"
        digest = subprocess.check_output(["b3sum", "--no-names", manifest], text=True).strip()
        info = record["sdk"] if name == "RoninSDK" else record["games"][name]
        require(digest == info["manifest_blake3"], f"damaged manifest {name}")

    for folder in ("home", "tmp", "host"):
        (work / folder).mkdir()
    (work / "host/node").symlink_to(Path(node).resolve())
    policy = """(version 1) (allow default)
        (deny network*)
        (deny file-read* file-write* (subpath (param "SOURCE")))
        (deny file-write* (subpath (param "SDK"))
                          (subpath (param "GAME1")) (subpath (param "GAME2")))"""
    sandbox = ["/usr/bin/sandbox-exec", "-D", f"SOURCE={ROOT}", "-D", f"SDK={kit}",
               "-D", f"GAME1={work / 'Santuario'}", "-D", f"GAME2={work / 'Lanternas'}",
               "-p", policy]

    def installed(*args, authoring=False):
        path = f"{kit}/bin:{work}/host" if authoring else ""
        raw = subprocess.check_output(
            [*sandbox, *args], cwd=work, timeout=150,
            env={"HOME": str(work / "home"), "TMPDIR": str(work / "tmp"), "PATH": path})
        result = json.loads(raw)
        require(result["ok"], args)
        return result

    output = {"schema_version": 1, "network": False, "checkout_access": False,
              "temporary_home": True, "player_path": "", "games": {}}
    for name, game in record["games"].items():
        title = game["project_id"]
        replay = PROOF / title / "victory.replay.json"
        shutil.copy(replay, work / "play.json")
        (work / "inputs.json").write_text(json.dumps(load(replay)["inputs"]))
        if title == "courtyard":
            project = work / title
            installed(kit / "bin/ronin", "example", "copy", "shrine", "--out", project,
                      "--json", authoring=True)
        else:
            project = shutil.copytree(kit / "examples" / title, work / ("example-" + title))
        match = installed(kit / "bin/ronin", "--root", project, "replay", "play.json",
                          "--json", authoring=True)["result"]
        require(match["strict"] and match["state"]["digest"] ==
                load(PROOF / title / "run.json")["final_digest"], f"replay drift {title}")
        sessions = []
        for mode in ("--headless", "--auto-start"):
            result = installed(work / name / "ronin-player", mode, "--silent",
                               "--inputs", "inputs.json", "--seed", "48291",
                               "--expect-victory", "--json")
            state = result["game"]
            require(result["package"]["verified"] and result["package"]["project_id"] == title,
                    f"package {title}")
            for key in ("flags", "items", "tick", "events", "position"):
                require(state[key] == match["state"][key], f"state mismatch {title}/{key}")
            sessions.append(result)
        require(sessions[0]["game"] == sessions[1]["game"], f"desktop drift {name}")
        require(sessions[1]["backend"] == "Metal", f"no Metal {name}")
        output["games"][name] = {
            "verified": True, "strict_authoring_replay": True,
            "authoring": "example copy shrine" if title == "courtyard" else "sdk example",
            "desktop_equals_headless": True, "backend": sessions[1]["backend"],
            "frames": sessions[1]["frames"], "tick": state["tick"],
            "digest": state["digest"], "victory": state["flags"]["victory"]}

    shutil.copytree(PROOF / "challenge/lanterns", work / "lanterns")
    report = installed(work / "host/node", "lanterns/design/recreate.mjs", "rebuild",
                       authoring=True)
    require(report["sameManifest"] and report["victory"], "failed external reconstruction")
    output.update(challenge=report, ok=True)
    return output


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="Ronin RC 雪 ", dir="/private/tmp") as folder:
        print(json.dumps(verify(Path(folder)), ensure_ascii=False, indent=2))
