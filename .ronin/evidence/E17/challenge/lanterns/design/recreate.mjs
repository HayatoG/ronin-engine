// Rebuild every authored asset and script revision in a fresh subdirectory.
// Usage from work with the installed SDK on PATH: node lanterns/design/recreate.mjs proof
import {copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync} from "node:fs";
import {execFileSync} from "node:child_process";
import assert from "node:assert/strict";
const name=process.argv[2];
if(!name || !/^[a-z0-9_-]+$/.test(name) || existsSync(name))throw Error("Choose a fresh simple directory name");
mkdirSync(name);
const base=name+"/lanterns";
let seq=0;
function call(tool,...args){
  const out=execFileSync(tool,[...args,"--json"],{encoding:"utf8"});
  const r=JSON.parse(out);
  writeFileSync(name+"/"+ ++seq +".json",out);
  assert.equal(r.ok,true);
  return r;
}
const run=(...args)=>call("ronin","--root",base,...args);
function batch(key){
  const file="lanterns/design/"+key+".json";
  const planned=run("plan","--batch",file).changed;
  const previous=JSON.parse(readFileSync("lanterns/evidence/plan-"+({lanterns:1,align:2,flowers:3})[key]+".json","utf8"));
  assert.deepEqual(planned,previous.changed);
  assert.deepEqual(run("apply","--batch",file).changed,planned);
}
call("ronin","new",base,"--template","third-person");
const toml=base+"/ronin.toml";
writeFileSync(toml,readFileSync(toml,"utf8").replace("[project]",'[project]\ntitle = "A Vigília das Lanternas"'));
run("check");
batch("lanterns");
batch("align");
copyFileSync("lanterns/design/attempt1/main.ts.txt",base+"/src/main.ts");
run("compile");run("check");
batch("flowers");
copyFileSync("lanterns/src/main.ts",base+"/src/main.ts");
for(const id of ["complete_run","negative","retreat"])copyFileSync("lanterns/tests/"+id+".json",base+"/tests/"+id+".json");
run("compile");
assert.equal(run("check").revision,JSON.parse(readFileSync("lanterns/evidence/check.json","utf8")).revision);
const last=run("test","--scenario","complete_run","--headless").result.final;
assert.equal(last.flags.victory,true);
assert.equal(run("test","--scenario","negative","--headless").result.final.flags.victory,false);
assert.equal(run("replay","lanterns/complete_run.replay.json","--seek","380").result.state.digest,last.digest);
const dist=base+"/dist";
const build=run("build","--target","host","--release","--out",dist).result;
const game=call(dist+"/ronin-player","--headless","--inputs","lanterns/inputs.json","--seed","48291","--expect-victory").game;
assert.deepEqual(game,JSON.parse(readFileSync("lanterns/evidence/player.json","utf8")).game);
const equal=build.manifest_blake3===JSON.parse(readFileSync("lanterns/evidence/build.json","utf8")).result.manifest_blake3;
console.log(JSON.stringify({ok:true,steps:seq,project:base,sameManifest:equal,manifest:build.manifest_blake3,final:game.digest,victory:game.flags.victory}));
