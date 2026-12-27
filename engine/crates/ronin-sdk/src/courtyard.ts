import { defineGame } from "@ronin/sdk";

export default defineGame({
  onInteract(ctx, { actor, target }) {
    const { flags, inventory } = ctx;
    const emit = (name: string) => ctx.events.emit(name, { target });
    const grant = (item: string) => {
      const delta = 1 - inventory.count(actor, item);
      if (delta !== 0) inventory.add(actor, item, delta);
    };

    if (target === "key" && !flags.get("key_taken")) {
      flags.set("key_taken", true);
      grant("key");
      ctx.entities.hide(target);
      emit("key_collected");
    } else if (target === "gate_frame" && !flags.get("gate_open")) {
      if (inventory.count(actor, "key") === 1) {
        inventory.add(actor, "key", -1);
        flags.set("gate_open", true);
        ctx.animation.play(target, "open");
        emit("gate_opened");
      } else {
        emit("gate_denied");
      }
    } else if (target === "reward_chest" && flags.get("crossed") && !flags.get("chest_open")) {
      grant("seal");
      flags.set("chest_open", true);
      ctx.animation.play(target, "open");
      emit("seal_collected");
    } else if (target === "altar" && inventory.count(actor, "seal") === 1 &&
               flags.get("chest_open") && !flags.get("victory")) {
      inventory.add(actor, "seal", -1);
      flags.set("victory", true);
      emit("victory");
    } else {
      emit("interaction_denied");
    }
  }
});
