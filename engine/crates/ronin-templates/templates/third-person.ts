import { defineGame } from "@ronin/sdk";

// Movement, the follow camera and idle/walk blending are built in.
// Add game-specific behavior here. The engine runs this hook at 60 Hz.
export default defineGame({
  onTick(ctx) {
    if (ctx.tick === 1) ctx.ui.objective("Explore o jardim");
  },
});
