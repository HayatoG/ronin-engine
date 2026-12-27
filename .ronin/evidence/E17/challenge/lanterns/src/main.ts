import { defineGame, type Context } from "@ronin/sdk";

const breathTicks = 36;
const range = 1.55; // Same radius as the lantern prefab.
const lamps = ["reed", "brook", "moon"] as const;
type Lamp = typeof lamps[number];
const names: Record<Lamp, string> = {
  reed: "Junco", brook: "Riacho", moon: "Lua",
};

function isLamp(id: unknown): id is Lamp {
  return id === "reed" || id === "brook" || id === "moon";
}

function inReach(ctx: Context, id: Lamp) {
  if (ctx.flags.get("kept_" + id)) return false;
  const player = ctx.entities.get(ctx.actor);
  const lamp = ctx.entities.get(id);
  if (!player || !lamp) return false;
  const [x, y, z] = player.position;
  return Math.hypot(x - lamp.position[0], y - lamp.position[1], z - lamp.position[2]) <= range;
}

function hint(ctx: Context, text: string) {
  const count = ctx.inventory.count(ctx.actor, "lanterna");
  const message = count + "/3  |  " + text;
  if (ctx.state.get("hud") === message) return;
  ctx.ui.objective(message);
  ctx.state.set("hud", message);
}

function pauseMessage(ctx: Context, text: string) {
  hint(ctx, text);
  ctx.state.set("until", ctx.tick + 75);
}

function inhale(ctx: Context, id: Lamp, ticks: number) {
  const percent = Math.floor(ticks * 10 / breathTicks) * 10;
  hint(ctx, names[id] + "  |  Segure E   " + percent + "%");
}

function collect(ctx: Context, id: Lamp) {
  ctx.flags.set("kept_" + id, true);
  ctx.entities.hide(id);
  ctx.inventory.add(ctx.actor, "lanterna", 1);
  ctx.events.emit("lantern_collected", { id });
  ctx.audio.play("seal_collected", id);
  if (lamps.every(lamp => ctx.flags.get("kept_" + lamp))) {
    hint(ctx, "Vigília completa!  R para reiniciar");
    ctx.flags.set("victory", true);
    ctx.events.emit("victory");
  } else {
    pauseMessage(ctx, names[id] + "  |  Luz guardada!");
  }
}

export default defineGame({
  onTick(ctx) {
    if (ctx.flags.get("victory")) return;
    const id = ctx.state.get("breath");
    const first = ctx.state.get("first");
    if (isLamp(id) && typeof first === "number") {
      // One press starts one breath. Continuing to hold cannot start another.
      const ticks = ctx.tick - first + 1;
      const close = inReach(ctx, id);
      if (!close || !ctx.actions.isHeld("interact")) {
        ctx.state.set("breath", null);
        ctx.events.emit("breath_broken", { id, ticks, close });
        ctx.audio.play("interaction_denied", ctx.actor);
        pauseMessage(ctx, close ? "Tente de novo. Segure E" : "Volte para perto da luz");
      } else if (ticks >= breathTicks) {
        ctx.state.set("breath", null);
        collect(ctx, id);
      } else {
        inhale(ctx, id, ticks);
      }
      return;
    }

    const nearby = lamps.find(lamp => inReach(ctx, lamp));
    const until = ctx.state.get("until");
    if (typeof until === "number" && ctx.tick < until) return;
    if (nearby) {
      hint(ctx, "Segure E junto à lanterna");
    } else {
      hint(ctx, "Recolha as lanternas. Segure E perto delas");
    }
  },
  onInteract(ctx, { target }) {
    if (ctx.flags.get("victory") || ctx.state.get("breath")) return;
    // The engine validates line of sight and chooses the target on the press.
    if (!isLamp(target) || !inReach(ctx, target)) {
      ctx.events.emit("empty_reach");
      ctx.audio.play("interaction_denied", ctx.actor);
      pauseMessage(ctx, "Chegue perto de uma lanterna");
      return;
    }
    ctx.state.set("breath", target);
    ctx.state.set("first", ctx.tick);
    ctx.events.emit("breath_started", { id: target });
    inhale(ctx, target, 1);
  }
});
