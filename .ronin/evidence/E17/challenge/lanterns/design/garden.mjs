// Run from the parent of lanterns after the title change and a fresh check.
// Generate a public authoring envelope. Only ronin apply publishes assets.
import { readFileSync, writeFileSync } from "node:fs";
const project = "lanterns";
const revision = JSON.parse(readFileSync(project + "/evidence/title.json", "utf8")).revision;
const operations = [];
const scene = "main";
const put = entity => operations.push({op:"entity.create", scene, entity});
const place = (id, asset, translation, solid=false) => put({id,components:{
  Transform:{translation}, Renderable:{asset}, ...(solid?{Collider:{source:"asset"}}:{})
}});
const component = (entity_id,component,value) => operations.push({op:"component.set", scene, entity_id, component, value});
const tau = Math.PI * 2;
const axis = (i, a) => [0,1,2,3].map(j => j===i ? Math.sin(a/2) : j===3 ? Math.cos(a/2) : 0);
const pitch = a => axis(0,a), yaw = a => axis(1,a), roll = a => axis(2,a);
const row = (count,step) => ({kind:"linear",count,step});
const wheel = (count,y) => ({kind:"radial",count,center:[0,y,0],step_rad:tau/count});
const palette = {
  soot:[.012,.013,.033,1], ink:[.011,.022,.065,1], roof:[.022,.052,.105,1],
  cedar:[.22,.036,.034,1], vermilion:[.62,.06,.018,1], knot:[.73,.024,.038,1],
  gold:[.85,.40,.052,1], bronze:[.42,.15,.052,1],
  heart:[1,.61,.083,1], silk:[1,.2,.013,1], lemon:[1,.87,.36,1],
  moss:[.025,.17,.137,1], grass:[.055,.29,.20,1], leaf:[.19,.35,.2,1], bud:[.84,.31,.22,1],
  pearl:[.14,.15,.23,1], slate:[.063,.082,.158,1], dusk:[.03,.052,.118,1],
  water:[.014,.069,.145,1], pool:[.024,.103,.14,1]
};
const emission = {heart:[1,.45,.05], silk:[.90,.08,.004], lemon:[1,.8,.37], gold:[.12,.036,.001], bud:[.15,.036,.033]};
function model(asset_id, draw) {
  const materials={}, surfaces={}, nodes={};
  const paint=(m,c,e)=>{materials[m]=c;if(e)surfaces[m]={emissive:e}};
  function part(kind,id,m,pivot,size,rotation,array,segments=12) {
    if(!materials[m])paint(m,palette[m],emission[m]);
    nodes[id]={kind,material:m,pivot,size,rotation,array,...(kind==="box"?{}:{segments})};
  }
  const box=(...a)=>part("box",...a), cylinder=(...a)=>part("cylinder",...a), sphere=(...a)=>part("sphere",...a);
  draw({box,cylinder,sphere,paint});
  operations.push({op:"forge.create", asset_id, recipe:{
    schema_version:1, seed:48291, parameters:{}, materials, surfaces,nodes
  }});
}

// A ribbed lamp with lacquered cap, gold grip, two paper shades and silk fringe.
model("silk_moth", ({box,cylinder,sphere,paint})=>{
  paint("honey",[1,.28,.018,.11],[.38,.08,.001]);
  paint("aura",[1,.35,.015,.055],[.09,.012,0]);
  cylinder("paper","heart",[0,1.15,0],[.62,.46,.62],yaw(tau/24));
  sphere("folds","silk",[0,1.15,0],[.60,.75,.60]);
  cylinder("neck","soot",[0,1.515,0],[.335,.085,.335]);
  cylinder("brim","bronze",[0,1.46,0],[.51,.065,.51]);
  cylinder("rim","gold",[0,.84,0],[.48,.065,.48]);
  cylinder("base","soot",[0,.79,0],[.33,.055,.33]);
  cylinder("stem","gold",[0,.746,0],[.12,.075,.12]);
  sphere("grip","knot",[0,.69,0],[.108,.108,.108]);
  cylinder("tail","knot",[0,.54,0],[.088,.226,.088]);
  cylinder("tip","gold",[0,.446,0],[.092,.037,.092]);
  box("ribs","bronze",[.303,1.15,0],[.023,.47,.026],undefined,wheel(6,1.15));
  box("upper_ribs","gold",[.269,1.416,0],[.013,.12,.026],roll(.68),wheel(6,1.416));
  box("lower_ribs","gold",[.269,.887,0],[.013,.12,.026],roll(-.68),wheel(6,.887));
  cylinder("wire","vermilion",[0,.94,0],[.634,.021,.634],yaw(tau/24),row(2,[0,.42,0]));
  box("seal","vermilion",[0,1.15,.307],[.21,.21,.019],roll(tau/8),wheel(6,1.15));
  box("flare","lemon",[0,1.15,.324],[.124,.124,.018],roll(tau/8),wheel(6,1.15));
  for(let i=0;i<10;i++){
    const a=(i+.5)*Math.PI/10;
    box("handle_"+i,"bronze",[.148*Math.cos(a),1.55+.148*Math.sin(a),0],[.054,.025,.025],roll(a+Math.PI/2));
  }
  sphere("breath","aura",[0,1.15,0],[.97,1.08,.97]);
  cylinder("warmth","honey",[0,.046,0],[1.56,.009,1.56],undefined,undefined,28);
  cylinder("echo","aura",[0,.035,0],[2.25,.008,2.25],undefined,undefined,28);
  for(let i=0;i<7;i++){
    const a=i*2.37;
    const s=i%2?.045:.028;
    box("spark_"+i,i%2?"heart":"lemon",[.46*Math.cos(a),.59+i*.19,.375*Math.sin(a)],[s,s,s],roll(tau/8));
  }
});
model("lotus_stone",({box,cylinder,sphere})=>{
  cylinder("rock","ink",[0,.10,0],[.84,.16,.84]);
  cylinder("inlay","bronze",[0,.174,0],[.825,.036,.825]);
  cylinder("step","roof",[0,.2,0],[.71,.04,.71]);
  sphere("petals","pearl",[0,.253,.205],[.16,.091,.33],pitch(-.39),wheel(8,.253),8);
  cylinder("pollen","gold",[0,.247,0],[.24,.042,.24]);
});

operations.push({op:"prefab.create",prefab:{schema_version:1,prefab_id:"lantern",components:{
  Tag:{value:"lantern"},Renderable:{asset:"silk_moth"},Interaction:{action:"collect",range_m:1.55}
}}});
for(const [id,x,z] of [["reed",1.55,.35],["brook",-1.55,-3.3],["moon",1.55,-7.0]]){
  put({id,prefab:"lantern",components:{Transform:{translation:[x,0,z]}}});
  place("bloom_"+id,"lotus_stone",[x,0,z],true);
}

// Two flanking covered walks. The corners of the little tiled roofs turn up.
model("eaves",({box,cylinder})=>{
  const pair = row(2,[0,0,3.68]);
  box("plinth","slate",[0,.15,-1.84],[.63,.3,.63],undefined,pair);
  box("cap","bronze",[0,.305,-1.84],[.40,.078,.40],undefined,pair);
  cylinder("pillar","cedar",[0,1.52,-1.84],[.265,2.42,.265],undefined,pair);
  cylinder("brace","gold",[0,2.46,-1.84],[.28,.092,.28],undefined,pair);
  cylinder("shoe","soot",[0,.53,-1.84],[.292,.37,.292],undefined,pair);
  box("shoulder","cedar",[0,2.645,-1.84],[1.12,.137,.39],undefined,pair);
  box("lintel","cedar",[0,2.789,0],[.6,.17,4.2]);
  box("bead","bronze",[0,2.896,0],[1.2,.046,4.56]);
  for(let s of [-1,1]){
    box("jade"+s,"roof",[s*.395,3.084,0],[.9,.136,4.64],roll(-s*.32));
    box("lip"+s,"ink",[s*.907,2.997,0],[.265,.112,4.73],roll(s*.286));
    box("edge"+s,"gold",[s*1.027,3.02,0],[.032,.069,4.758]);
    box("bracket"+s,"vermilion",[s*.308,2.501,-1.84],[.51,.113,.12],roll(s*.59),pair);
    box("fret"+s,"cedar",[0,1.61,s*1.53],[.103,2,.077]);
    box("grille"+s,"vermilion",[0,1.68,s*1.23],[.086,1.97,.045]);
  }
  box("rail","cedar",[0,.72,0],[.14,.14,3.6]);
  box("low","cedar",[0,.49,0],[.11,.078,3.6]);
  box("spindle","cedar",[0,.62,-1.5],[.061,.23,.061],undefined,row(11,[0,0,.30]));
  cylinder("ridge","ink",[0,3.287,0],[.187,4.59,.187],pitch(tau/4));
  // Thin votive slips overhead distinguish these fixed lights from pickups.
  const slips=row(5,[0,0,.39]);
  box("wire","bronze",[0,2.461,-.78],[.023,.50,.023],undefined,slips);
  box("slip","silk",[0,2.13,-.78],[.15,.41,.151],undefined,slips);
  box("knot","soot",[0,1.927,-.78],[.17,.048,.17],undefined,slips);
  box("star","heart",[0,2.15,-.78],[.159,.15,.159],undefined,slips);
});
for(let s of [-1,1]){
  for(let i=0;i<3;i++)place((s<0?"west_":"east_")+i,"eaves",[4.39*s,0,-7.1+4.78*i],true);
}

model("night_path",({box,cylinder,sphere})=>{
  // A paper-thin decorative layer above the template's solid paving.
  box("canal","water",[0,.004,-1],[11.972,.005,17.957]);
  box("path","soot",[0,.009,-1],[5.88,.005,17.954]);
  for(let x=-2;x<=2;x++){
    for(let p=0;p<2;p++){
      box("paver"+x+"_"+p,p?x===0?"pearl":"slate":x===0?"slate":"dusk",[1.086*x,.015,-9.5+p],[1.068,.008,.983],undefined,row(9,[0,0,2]));
    }
  }
  for(let side of [-1,1]){
    for(let i=0;i<2;i++)box("line"+side+"_"+i,"bronze",[side*(2.76+i*.1),.016,-1],[i?.015:.046,.012,17.95]);
    box("river"+side,"pool",[side*4.34,.009,-9.6],[2.74,.004,.56],undefined,row(18,[0,0,1]));
    box("stepping"+side,"gold",[side*2.816,.025,-9],[.157,.015,.157],yaw(tau/8),row(9,[0,0,2]));
    box("trim"+side,"bronze",[side*.685,.023,-8.996],[.93,.004,.022],undefined,row(8,[0,0,2]));
  }
  box("north","bronze",[0,.023,-9],[.29,.004,.29],yaw(tau/8),row(8,[0,0,2]));
  box("inlay","dusk",[0,.029,-9],[.207,.004,.207],yaw(tau/8),row(8,[0,0,2]));
  for(let i=0;i<17;i++){
    let u=2.38*i,s=i%2?1:-1,r=.34+.11*Math.cos(u);
    let x=s*(3.58+.27*Math.sin(u)),z=-9.3+i*.804;
    cylinder("pad"+i,i%3===0?"grass":"moss",[x,.025,z],[r,.019,r],undefined,undefined,8);
    if(i%3===0)sphere("blossom"+i,"bud",[x,.114,z],[.176,.172,.194],undefined,undefined,8);
  }
});
place("path","night_path",[0,0,0]);

model("rushes",({box,sphere})=>{
  for(let i=0;i<7;i++){
    const a=i*2.399, h=.45+.13*Math.cos(a)*Math.sin(i), x=.29*Math.cos(a), z=.46*Math.sin(a);
    box("reed_"+i,i%2?"grass":"moss",[x,h/2,z],[.064,h,.101],roll(x*1.6));
    if(i%3===0)sphere("dew_"+i,i?"bud":"heart",[x*.65,h,z],[.088,.09,.088],undefined,undefined,6);
  }
});
for(let i=0;i<6;i++)for(let s of [-1,1])place("leaf_"+i+"_"+s,"rushes",[3.41*s,0,-8.5+i*2.47+s*.42]);

// Late evening over the wall. A layered cyclorama, cut-paper hills and sun.
model("evening",({box,cylinder,sphere,paint})=>{
  const bands=[[.96,.243,.14],[.76,.151,.15],[.53,.099,.146],[.39,.077,.142],[.26,.061,.152],[.15,.043,.135],[.095,.036,.116],[.054,.028,.111],[.034,.021,.095],[.022,.017,.068]];
  bands.forEach((c,i)=>{
    const id="haze"+i;paint(id,[...c,1],c.map(v=>v*.37));
    const height=i===9?22:.61;
    box(id,id,[0,1.15+i*.605+height/2,-18.5],[41.2,height,.064],undefined,wheel(4,0));
  });
  cylinder("moon","lemon",[.06,3.09,-17.86],[2.05,.15,2.05],pitch(tau/4),undefined,36);
  for(let i=0;i<11;i++){
    const x=(i-5)*3.25;
    sphere("hill"+i,i%2?"ink":"roof",[x,.5,-16.8+.11*Math.cos(i)],[6.1,4.6+.105*Math.abs(x)+Math.cos(2.4*i),2.27],roll(.18*Math.cos(i)),undefined,8);
  }
  for(let i=0;i<22;i++){
    const x=-15+i*1.4,y=5.16+2.88*Math.sin(2.14*i)**2,s=i%4?.042:.1;
    box("star"+i,i%4?"gold":"heart",[x,y,-18.1],[s,s,.053],roll(tau/8));
  }
});
place("evening","evening",[0,0,0]);
component("sun","Light",{color:[.96,.56,.395],intensity:.62});
component("sun","Transform",{rotation_xyzw:pitch(-.335)});
writeFileSync(project+"/design/lanterns.json",JSON.stringify({schema_version:1,project_id:project,request_id:"evening-v1",expected_revision:revision,operations},null,2)+"\n");
