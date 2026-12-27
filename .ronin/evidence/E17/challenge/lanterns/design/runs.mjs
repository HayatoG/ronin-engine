import { writeFileSync } from "node:fs";
const axis = (tick,action,value) => ({tick,action,value});
const x = (tick,value) => axis(tick,"move_x",value);
const z = (tick,value) => axis(tick,"move_y",value);
const hold = (tick,release) => [axis(tick,"interact",1),axis(release,"interact",0)];
const event = (name,equals,from_tick,to_tick) => ({kind:"event_count",name,equals,from_tick,to_tick});
const item = equals => ({kind:"item_at_end",name:"lanterna",equals});
const flag = (name,equals) => ({kind:"custom_flag_at_end",name:"kept_"+name,equals});
const victory = (tick,equals) => ({kind:"flag_at_tick",name:"victory",tick,equals});
const absent = {kind:"flag_throughout",name:"victory",equals:false};
const finish = (id,max_ticks,inputs,assertions) => {
  const data={schema_version:1,id,fixture:"main",seed:48291,max_ticks,inputs,assertions};
  writeFileSync("lanterns/tests/"+id+".json",JSON.stringify(data,null,2)+"\n");
};

const toReed=[x(1,1),z(1,1),x(19,0),z(47,0)];
const toBrook=[z(108,1),x(154,-1),x(188,0),z(188,0)];
const toMoon=[x(248,1),z(248,1),x(264,0),z(321,0)];
const firstTwo=[...toReed,...hold(51,96),...toBrook,...hold(195,239)];
finish("complete_run",380,[...firstTwo,...toMoon,...hold(330,374)],[
  event("breath_started",3),event("breath_broken",0),event("lantern_collected",3),
  ...[86,230,365].map(t=>event("lantern_collected",1,t,t)),
  item(3),flag("reed",true),flag("brook",true),flag("moon",true),
  event("victory",0,1,364),victory(364,false),victory(365,true),event("victory",1),
  {kind:"flag_at_end",name:"victory",equals:true},
  {kind:"contact_seen",entity:"ground",equals:true},
  {kind:"contact_seen",entity:"boundary",equals:false}
]);
// Press before getting close, interrupt a breath, then linger at an empty plinth.
finish("negative",307,[
  ...toReed.slice(0,2),...hold(4,10),...toReed.slice(2),...hold(51,61),...hold(63,103),
  ...toBrook,...hold(195,239),...hold(250,300)
],[
  absent,event("victory",0),item(2),flag("reed",true),flag("brook",true),flag("moon",false),
  event("breath_broken",1),event("empty_reach",2),event("lantern_collected",0,1,96),
  event("lantern_collected",2),event("lantern_collected",0,231,307)
]);
finish("retreat",121,[...toReed,...hold(51,109),z(53,-1),z(90,0)].sort((a,b)=>a.tick-b.tick),[
  absent,item(0),event("breath_started",1),event("breath_broken",1),event("lantern_collected",0)
]);
