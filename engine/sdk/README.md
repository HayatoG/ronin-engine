
```typescript
import { defineGame } from "@ronin/sdk";

export default defineGame({
  onInteract(ctx, event) {
    if (event.target !== "reward_chest") return;
    if (!ctx.flags.get("gate_open")) return;
    if (ctx.flags.get("chest_open")) return;

    ctx.flags.set("chest_open", true);
    ctx.animation.play(event.target, "open");
    ctx.inventory.add(event.actor, "seal", 1);
    ctx.events.emit("seal_collected", { actor: event.actor });
  }
});
```
