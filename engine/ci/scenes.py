"""Package a two-scene game in isolation, then run the installed player without a toolchain."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ENGINE = Path(__file__).resolve().parents[1]
BINS = Path(os.environ.get("CARGO_TARGET_DIR", ENGINE / "target")).resolve() / "debug"
SUFFIX = ".exe" if os.name == "nt" else ""


def run(*args, **kw):
    result = subprocess.run([*args, "--json"], capture_output=True, text=True, **kw)
    if result.returncode:
        raise RuntimeError(f"{args}: {result.stdout} {result.stderr}")
    data = json.loads(result.stdout)
    assert data["ok"], data
    return data.get("result", data)


def fixture(game):
    shutil.copytree(ENGINE / "examples/lanterns", game, ignore=shutil.ignore_patterns(".ronin", "dist"))
    original = game / "scenes/main.scene.json"
    rows = json.loads(original.read_text())["entities"]
    original.unlink()
    for scene, extra in [("village", "garden"), ("house", "loto_flor")]:
        selected = [row for row in rows if row["id"] in {"player", "player_camera", "sun", "ground", extra}]
        doc = {"schema_version": 1, "scene_id": scene, "entities": selected}
        (game / f"scenes/{scene}.scene.json").write_text(json.dumps(doc))
    (game / "ronin.toml").write_text("""[project]
schema_version = 1
id = "travel"
entry_scene = "scenes/village.scene.json"
[simulation]
seed = 48291
tick_hz = 60
[gameplay]
language = "typescript"
entry = "src/main.ts"
sdk_major = 2
[assets]
manifest = "assets/manifest.json"
[routes.enter]
from = "village"
to = "house"
spawn = [1.0, 0.0, 2.0]
[routes.leave]
from = "house"
to = "village"
spawn = [-1.0, 0.0, 3.0]
""")
    (game / "src/main.ts").write_text("""import { defineGame } from "@ronin/sdk";
export default defineGame({
  onTick(ctx) {
    if (ctx.tick === 1) ctx.inventory.add(ctx.actor, "ticket", 1);
    if (ctx.actions.isPressed("enter") || ctx.actions.isPressed("leave")) {
      const n = Number(ctx.state.get("visits") ?? 0) + 1;
      ctx.state.set("visits", n);
      ctx.events.emit("arrived", { visit: n });
    }
  }
});
""")


def main():
    with tempfile.TemporaryDirectory(prefix="ronin-routes-") as tmp:
        work = Path(tmp)
        game, package = work / "game", work / "build"
        fixture(game)
        cli = BINS / ("ronin" + SUFFIX)
        subprocess.run(["python3", "-B", "tools/notices.py", BINS / "ronin-notices"],
                       cwd=ENGINE, stdout=subprocess.DEVNULL, check=True)
        run(cli, "--root", game, "build", "--release", "--out", package)
        content = package / "Content"
        assert {p.name for p in (content / "scenes").iterdir()} == {"village.scene.json", "house.scene.json"}
        assert {p.name for p in (content / "assets/runtime").iterdir()} == {"garden", "floor", "ronin", "loto"}
        assert not list(content.rglob("*.ts"))
        inputs = work / "inputs.json"
        slot = work / "slot.json"
        frames = [{}] + [{"held": [name]} for _ in range(10) for name in ("enter", "enter", "leave", "leave")]
        inputs.write_text(json.dumps(frames))
        player = package / ("ronin-player" + SUFFIX)
        def play(*extra):
            env = {**os.environ, "PATH": "", "HOME": str(work)}
            return run(player, "--headless", "--silent", "--inputs", inputs, "--save", slot,
                       *extra, cwd=work, env=env)["game"]
        tape = work / "travel.json"
        final = play("--save-at", "20", "--record", tape)
        assert final["tick"] == 41 and final["scene"] == "village"
        assert final["script_state"]["visits"] == 20 and final["inventory"]["ticket"] == 1
        assert abs(final["position"][0] + 1.) < 0.01
        assert final == play("--load")
        assert len(json.loads(tape.read_text())["routed"]) == 20
        run(cli, "--root", content, "replay", tape)
        subprocess.run(["cargo", "test", "--locked", "--offline", "-p", "ronin-game",
                        "--test", "transitions", "--", "--ignored"], cwd=ENGINE,
                       env={**os.environ, "RONIN_TEST_CONTENT": str(content)}, check=True)
        print(json.dumps({"round_trips": 10, "resume_tick": 20, "visits": 20,
                          "save_matches": True, "player_path_empty": True, "digest": final["digest"]}))


if __name__ == "__main__":
    main()
