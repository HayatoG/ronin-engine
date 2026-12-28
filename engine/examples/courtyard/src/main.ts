import { defineGame, type Context } from "@ronin/sdk";

// The scene assigns one role to each object. Store and compare the resolved
// instance IDs, so changing an entity name does not change its role.
function object(ctx: Context, role: string) {
  const matches = ctx.query.tag(role);
  return matches.length === 1 ? matches[0].id : undefined;
}

export default defineGame({
  onTick(ctx) {
    const { flags, inventory, actor } = ctx;
    if (ctx.tick === 1) {
      for (const key of ["key_taken", "gate_open", "crossed", "chest_open", "victory"])
        flags.set(key, false);
      for (const item of ["key", "seal"]) inventory.add(actor, item, 0);
    }
    for (const event of ctx.events.details()) {
      if (event.name === "passage" && event.direction === "forward" &&
          event.source === actor && event.target === object(ctx, "gate") &&
          flags.get("gate_open") && !flags.get("crossed")) {
        flags.set("crossed", true);
        ctx.events.emitFrom(actor, event.target, "gate_crossed", { target: event.target });
      }
    }
  },

  onInteract(ctx, { actor, action, target }) {
    const { flags, inventory } = ctx;
    const emit = (name: string) => ctx.events.emitFrom(actor, target, name, { target });

    if (target && action === "pickup" && target === object(ctx, "key") && !flags.get("key_taken")) {
      flags.set("key_taken", true);
      inventory.add(actor, "key", 1);
      ctx.entities.hide(target);
      emit("key_collected");
    } else if (target && action === "open" && target === object(ctx, "gate") && !flags.get("gate_open")) {
      if (inventory.count(actor, "key") === 1) {
        inventory.add(actor, "key", -1);
        flags.set("gate_open", true);
        ctx.animation.play(target, "open");
        emit("gate_opened");
      } else {
        emit("gate_denied");
      }
    } else if (target && action === "open" && target === object(ctx, "chest") &&
               flags.get("crossed") && !flags.get("chest_open")) {
      inventory.add(actor, "seal", 1);
      flags.set("chest_open", true);
      ctx.animation.play(target, "open");
      emit("seal_collected");
    } else if (target && action === "offer" && target === object(ctx, "altar") &&
               inventory.count(actor, "seal") === 1 && flags.get("chest_open") && !flags.get("victory")) {
      inventory.add(actor, "seal", -1);
      flags.set("victory", true);
      emit("victory");
    } else {
      emit("interaction_denied");
    }
  }
});
