// Compare direct tests, strict replays and both players. Release has its own scene revision.
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
const read=p=>JSON.parse(readFileSync("lanterns/"+p+".json","utf8"));
function report(id){
  const x=read("evidence/"+id);
  assert.equal(x.ok,true,id);
  return x.result ?? x;
}
const gameplay=({revision,digest,...game})=>game;
const won=report("complete_run").final, lost=report("negative").final;
for(const [file,expected,items,victory] of [["replay",won,3,true],["replay-negative",lost,2,false]]){
  const result=report(file);
  assert.equal(result.strict,true);
  assert.equal(result.header.seed,48291);
  assert.equal(result.state.digest,expected.digest);
  assert.equal(result.state.items.lanterna,items);
  assert.equal(result.state.flags.victory,victory);
}
assert.deepEqual(read("inputs"),read("complete_run.replay").inputs);
assert.equal(report("source-player").game.digest,won.digest);
assert.deepEqual(report("player").game,report("sdk-player").game);
for(const [source,player] of [[won,"player"],[lost,"player-negative"]]){
  const run=report(player);
  assert.equal(run.package.verified,true);
  assert.equal(run.package.project_id,"lanterns");
  assert.deepEqual(gameplay(source),gameplay(run.game));
}
const before=report("before-last").game, end=report("at-last").game;
assert.equal(before.tick,364);
assert.equal(before.items.lanterna,2);
assert.equal(before.flags.victory,false);
assert.equal(end.tick,365);
assert.equal(end.items.lanterna,3);
assert.equal(end.flags.victory,true);
assert.deepEqual(end.events,["lantern_collected","victory"]);
assert.equal(report("retreat").final.flags.victory,false);
const scene=read("scenes/main.scene");
assert.deepEqual(scene.entities.filter(e=>e.prefab==="lantern").map(e=>e.id).sort(),["brook","moon","reed"]);
console.log(JSON.stringify({ok:true,seed:48291,inputs:read("inputs").length,strictReplays:2,packageVerified:true,
  assertions:["complete_run","negative","retreat","walk"].reduce((a,k)=>a+report(k).assertions.length,0),
  victoryAt:end.tick,lanterns:end.items.lanterna,negative:lost.flags.victory,sourceDigest:won.digest,
  releaseDigest:report("player").game.digest,matchingAllGameFieldsExcept:["digest","revision"]},null,2));
