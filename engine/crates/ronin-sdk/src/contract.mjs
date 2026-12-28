// Only bundled SDK sources and the fixed test games arrive over stdin. The
// actual engine runs gameplay in QuickJS, with its own resource limits.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, readFileSync, mkdirSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";

const tools = process.argv[2];
const { sdk, example, courtyard, declarations, guide } = JSON.parse(readFileSync(0, "utf8"));
const esbuild = createRequire(join(tools, "package.json"))("esbuild");
const root = mkdtempSync(join(tmpdir(), "ronin-sdk-"));
try {
  const write = (name, text) => writeFileSync(join(root, name), text);
  write("tsconfig.json", readFileSync(join(tools, "tsconfig.json")));
  write("sdk.ts", sdk);
  mkdirSync(join(root, "src"));
  write("src/example.ts", example);
  write("src/courtyard.ts", courtyard);
  write("src/api.d.ts", declarations);
  const snippets = [...guide.matchAll(/```typescript\n([\s\S]+?)```/g)].map(match => match[1]);
  assert.equal(snippets.length, 3);
  assert.equal(snippets.at(-1), example);
  snippets.slice(0, -1).forEach((code, index) => write(`src/guide${index}.ts`, code));
  write("src/negative.ts", [
    'import {defineGame} from "@ronin/sdk";',
    'defineGame({onInteract(ctx, event){',
    '  // @ts-expect-error Interaction may have no target',
    '  ctx.animation.play(event.target, "oops");',
    '  // @ts-expect-error Resources are immutable',
    '  ctx.resources.all()[0].profile = "game-static";',
    '  // @ts-expect-error Failed lookups must be handled',
    '  ctx.entities.resolve("missing").value.position;',
    '  // @ts-expect-error Time is measured in seconds',
    '  const seconds: string = ctx.time.seconds;',
    '  // @ts-expect-error Input is a pair of numbers',
    '  const movement: number = ctx.actions.movement;',
    '  // @ts-expect-error A transition requires an explicit boolean guard',
    '  ctx.machines.transition("guard", "idle", "alert", 1);',
    '  // @ts-expect-error Entity positions require three coordinates',
    '  ctx.entities.spawn("guard", [0, 0], "idle");',
    '  // @ts-expect-error Flags require booleans',
    '  ctx.flags.set("bad", 1);',
    '  // @ts-expect-error Entity data is immutable',
    '  ctx.entities.all()[0].position[0] = 2;',
    '  // @ts-expect-error State cannot store functions',
    '  ctx.state.set("bad", () => 1);',
    '}});',
    '// @ts-expect-error Promises are not a gameplay callback result',
    'defineGame({async onTick() {}});'
  ].join("\n"));
  execFileSync(process.execPath, [
    join(tools, "node_modules/typescript/bin/tsc"),
    "--strict", "--noEmit", "--project", "tsconfig.json", "--pretty", "false"
  ], { cwd: root, stdio: "inherit", timeout: 30000 });
  function load(entry) {
    const bundle = esbuild.buildSync({
      absWorkingDir: root, entryPoints: [entry], tsconfig: "tsconfig.json",
      target: "es2020", platform: "neutral", format: "iife", globalName: "Ronin",
      bundle: true, write: false
    });
    return Function(bundle.outputFiles[0].text + "\nreturn Ronin;")();
  }
  const { defineGame } = load("sdk.ts");
  const chest = load("src/example.ts").default;
  const game = load("src/courtyard.ts").default;
  verify(defineGame, chest, game);
} finally {
  rmSync(root, { recursive: true });
}

function verify(defineGame, chest, game) {
  const actor = "player";
  const interact = target => ({ actor, target, entity: target,
    action: target === "altar" ? "offer" : target === "key" ? "pickup" : "open" });
  const req = {
    sdk_major: 2,
    resources: [{ id: "oak", profile: "game-static", revision: "rev_test" }],
    phase: "tick", tick: 60, seed: 43, actor,
    actions: { movement: [0, 1], look: [0, 0], pressed: ["jump"], held: ["jump"] },
    entities: [
      { id: actor, position: [0,0,0], tag: "hero" },
      { id: "reward_chest", position: [0,0,1], tag: "chest" },
      { id: "key", position: [0,0,2], tag: "key" },
      { id: "gate_frame", position: [0,0,3], tag: "gate" },
      { id: "altar", position: [0,0,4], tag: "altar" }
    ],
    interactions: [], events: [], inventory: {}, flags: {}, state: {}
  };
  assert.deepEqual(game(req), { sdk_major: 2, commands: [] });
  const lookup = defineGame({
    onTick(ctx) {
      assert.equal(ctx.resources.resolve("oak").value.profile, "game-static");
      assert.equal(ctx.resources.resolve("invalid").error.code, "E_RESOURCE_MISSING");
      const selected = ctx.entities.resolve("reward_chest");
      if (!selected.ok) ctx.state.set("error", selected.error.code);
    }
  });
  assert.equal(lookup(req).commands.length, 0);
  const expired = lookup({ ...req, entities: [req.entities[0]] });
  assert.equal(expired.commands[0].value, "E_ENTITY_EXPIRED");
  assert.throws(() => lookup({ ...req, sdk_major: 99 }), /E_SDK_VERSION/);
  const pair = { ...req, flags: { gate_open: true },
    interactions: [interact("reward_chest"), interact("reward_chest")] };
  assert.deepEqual(JSON.parse(JSON.stringify(chest(pair))).commands, [
    { op: "flag", key: "chest_open", value: true },
    { op: "play", entity: "reward_chest", clip: "open" },
    { op: "item", entity: actor, item: "seal", delta: 1 },
    { op: "emit", name: "seal_collected", data: { actor } }
  ]);
  const broken = { ...pair, inventory: { seal: 1000000 } };
  assert.throws(() => chest(broken), /E_SDK_ITEM/);
  assert.deepEqual(broken.flags, { gate_open: true });
  const names = result => result.commands.filter(x => x.op === "emit_from").map(x => x.name);
  assert.deepEqual(names(game(pair)), ["interaction_denied", "interaction_denied"]);
  const start = game({ ...req, interactions: [null, "gate_frame", "key", "key", "gate_frame"].map(interact) });
  assert.deepEqual(names(start), ["interaction_denied","gate_denied","key_collected","interaction_denied","gate_opened"]);
  assert.deepEqual(start.commands.filter(x => x.op === "hide"), [{ op: "hide", entity: "key" }]);
  assert.deepEqual(start.commands.filter(x => x.op === "item").map(x => x.delta), [1,-1]);
  const passage = { name: "passage", source: actor, target: "gate_frame", data: null, direction: "forward" };
  const cross = (...event_records) => game({ ...req, flags: { gate_open: true }, event_records });
  assert.deepEqual(names(cross({ ...passage, direction: "reverse" }, { ...passage, target: "arch" })), []);
  assert.deepEqual(names(cross(passage, passage)), ["gate_crossed"]);
  assert.deepEqual(names(game({ ...req, event_records: [passage] })), []);
  assert.deepEqual(names(game({ ...req, interactions: [{...interact("key"),action:"other"}] })), ["interaction_denied"]);
  assert.deepEqual(start.commands.filter(c => c.op === "emit_from").map(c => [c.source,c.target]),
      [null, "gate_frame", "key", "key", "gate_frame"].map(id => [actor,id]));
  const end = game({ ...req, flags: { crossed: true, gate_open: true }, events: ["gate_crossed"],
    interactions: ["altar", "reward_chest", "reward_chest", "altar", "altar"].map(interact) });
  assert.deepEqual(names(end), ["interaction_denied", "seal_collected", "interaction_denied", "victory", "interaction_denied"]);
  assert.deepEqual(end.commands.filter(x => x.op === "flag").map(x => x.key), ["chest_open", "victory"]);
  assert.deepEqual(end.commands.filter(x => x.op === "item").map(x => x.delta), [1,-1]);
  const sample = defineGame({
    migrate(ctx) { ctx.state.set("version", 2); },
    onTick(ctx) {
      assert.equal(ctx.time.seconds, ctx.tick / 60);
      assert(ctx.actions.isPressed("jump") && ctx.actions.isHeld("jump"));
      assert.deepEqual(ctx.query.near(ctx.entities.get(actor).position, 0), ctx.query.tag("hero"));
      ctx.entities.hide("reward_chest");
      const roll = [ctx.rng.next(), ctx.rng.int(64)];
      ctx.state.set("roll", roll);
      roll[0] = -1;
      ctx.events.emit("ready");
    },
    onInteract(ctx) {
      assert(ctx.entities.isHidden("reward_chest") && ctx.events.has("ready"));
      const roll = ctx.state.get("roll");
      assert(roll[0] >= 0 && roll[0] < 1 && Number.isInteger(roll[1]) && roll[1] < 64);
      ctx.audio.play("click", actor);
      ctx.ui.objective("Descubra a saída");
    }
  });
  assert.deepEqual(sample({ ...pair, phase: "migrate" }), { sdk_major: 2, commands: [{ op: "set", key: "version", value: 2 }] });
  assert.deepEqual(sample(pair), sample(pair));
  assert.notDeepEqual(sample(pair), sample({ ...pair, seed: 44 }));
  assert.notDeepEqual(sample(pair), sample({ ...pair, tick: 61 }));
  assert.deepEqual(sample(pair).commands.map(x => x.op), ["hide","set","emit","sound","objective","sound","objective"]);
  const fail = (onTick, expected) => assert.throws(() => defineGame({ onTick })(req), expected);
  fail(ctx => { try { ctx.inventory.add(actor, "key", -1); } catch {} }, /E_SDK_ROLLBACK/);
  fail(ctx => { ctx.ui.objective("a\nb"); }, /E_SDK_OBJECTIVE/);
  fail(ctx => { ctx.flags.set("!", true); }, /E_SDK_ID/);
  fail(ctx => { ctx.state.set("__proto__", true); }, /E_SDK_ID/);
  fail(ctx => { ctx.state.set("bad", [Infinity]); }, /E_SDK_JSON/);
  fail(ctx => { const cycle = []; cycle.push(cycle); ctx.state.set("cycle", cycle); }, /E_SDK_DEPTH/);
  fail(ctx => { ctx.state.set("long", Array(1025).fill(0)); }, /E_SDK_ARRAY/);
  fail(ctx => { for (let n = 0; n < 129; n++) ctx.events.emit("spam"); }, /E_SDK_COMMANDS/);
  fail(async () => {}, /E_SDK_SYNC/);
}
