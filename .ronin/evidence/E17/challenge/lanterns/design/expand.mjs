import {readFileSync,writeFileSync} from "node:fs";
import assert from "node:assert/strict";
const read = path => JSON.parse(readFileSync("lanterns/"+path,"utf8"));
const replay = read("complete_run.replay.json");
const test = read("tests/complete_run.json");
assert.equal(replay.schema_version,1);
assert.equal(replay.header.seed,48291);
const state={move_x:0,move_y:0,interact:0};
const inputs=[];
for(let tick=1;tick<=test.max_ticks;tick++){
  for(const change of test.inputs.filter(e=>e.tick===tick))state[change.action]=change.value;
  inputs.push({movement:[state.move_x,state.move_y],look:[0,0],held:state.interact?["interact"]:[]});
}
assert.deepEqual(inputs,replay.inputs);
writeFileSync("lanterns/inputs.json",JSON.stringify(inputs,null,2)+"\n");
console.log("Expanded",inputs.length,"ticks. Exact replay input match.");
