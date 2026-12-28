"""Drive state changes through the public SDK, player, save and strict replay."""
import json
from pathlib import Path
import shutil
import tempfile

from scenes import BINS, ENGINE, SUFFIX, run


SOURCE = """import { defineGame } from "@ronin/sdk";

export default defineGame({
  onTick(ctx) {
    const { machines, entities, tick } = ctx;
    if (tick === 1) {
      // Insert in reverse order. The listener order must follow stable ECS IDs.
      for (const id of ["bot_b", "bot_a"]) entities.spawn(id, [0, 0, 0], "idle", "state_changed");
    }
    if (tick === 2) {
      if (machines.transition("bot_b", "idle", "attack", false)) throw new Error("guard");
      ctx.state.set("initial", machines.get("bot_b")?.state ?? "missing");
    }
    if (tick === 3) {
      for (const id of ["bot_b", "bot_a"]) {
        if (!machines.transition(id, "idle", "alert", true)) throw new Error("not idle");
        if (machines.transition(id, "idle", "attack", true)) throw new Error("two edges");
      }
    }
    if (tick === 5) {
      if (!machines.transition("bot_b", "alert", "attack", true)) throw new Error("not alert");
      if (entities.resolve("bot_a").ok) throw new Error("listener survived");
    }
    if (tick === 7) ctx.state.set("last", machines.get("bot_b")?.state ?? "missing");
  },
  onEvent(ctx, listener, event) {
    const history = ctx.state.get("history");
    const entry = [ctx.tick, event.source, listener, ctx.machines.get(listener)?.state ?? "missing"];
    ctx.state.set("history", [...(Array.isArray(history) ? history : []), entry]);
    if (listener === "bot_a") {
      ctx.entities.remove(listener);
      const stale = ctx.entities.resolve(listener);
      if (stale.ok || stale.error.code !== "E_ENTITY_EXPIRED") throw new Error("stale ID");
    }
  }
});
"""


def main():
    with tempfile.TemporaryDirectory(prefix="ronin-machines-") as tmp:
        work = Path(tmp)
        root = work / "game"
        shutil.copytree(ENGINE / "examples/lanterns", root,
                        ignore=shutil.ignore_patterns(".ronin", "dist"))
        (root / "src/main.ts").write_text(SOURCE)
        cli = BINS / ("ronin" + SUFFIX)
        player = BINS / ("ronin-player" + SUFFIX)
        run(cli, "--root", root, "compile")
        slot = work / "slot.json"

        def play(*extra):
            return run(player, "--root", root, "--headless", "--silent",
                       "--frames", "8", "--save", slot, *extra)["game"]

        a, b = work / "a.json", work / "b.json"
        final = play("--record", a, "--save-at", "3")
        saved = json.loads(slot.read_text())["data"]
        machines = {row["id"]: row["components"]["StateMachine"] for row in saved["entities"]
                    if row["id"] in ("bot_a", "bot_b")}
        assert sorted(machines) == ["bot_a", "bot_b"]
        for machine in machines.values():
            assert machine["version"] == 1 and machine["state"] == "idle" and machine["pending"] == "alert"
        assert play("--load") == final
        assert play("--record", b) == final
        for tape in (a, b):
            run(cli, "--root", root, "replay", tape)
        digests = json.loads(a.read_text())["digests"]
        assert len(digests) == 8 and digests == json.loads(b.read_text())["digests"]
        state = final["script_state"]
        assert state["initial"] == "idle" and state["last"] == "attack", state
        assert state["history"] == [[4, "bot_a", "bot_a", "alert"], [4, "bot_a", "bot_b", "alert"],
                                    [4, "bot_b", "bot_b", "alert"], [6, "bot_b", "bot_b", "attack"]], state
        print(json.dumps({"replays": 2, "resume_tick": 3, "saved_components": machines,
                          "state": state, "digests": digests}))


if __name__ == "__main__":
    main()
