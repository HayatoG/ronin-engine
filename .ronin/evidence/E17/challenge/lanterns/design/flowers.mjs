import { readFileSync, writeFileSync } from "node:fs";
const {revision} = JSON.parse(readFileSync("lanterns/evidence/before-text.json","utf8"));
const materials={
  fern:[.03,.19,.116,1],reed:[.15,.34,.13,1],
  shadow:[.023,.098,.105,1],coral:[.89,.076,.13,1],
  apricot:[1,.29,.16,1],nectar:[1,.67,.089,1]
};
const surfaces={nectar:{emissive:[1,.33,.02]},apricot:{emissive:[.14,.021,.003]}};
const nodes={};
const up=(angle)=>[Math.sin(angle/2),0,0,Math.cos(angle/2)];
function petal(name,material,size,y,z,angle,count){
  nodes[name]={kind:"sphere", material, size, pivot:[0,y,z], rotation:up(-angle), segments:7,
    array:{kind:"radial",count,step_rad:2*Math.PI/count,center:[0,0,0]}};
}
petal("leaf","shadow",[.27,.105,.608],.123,.199,.28,5);
petal("blade","fern",[.179,.12,.56],.196,.206,.49,7);
petal("shoot","reed",[.12,.083,.431],.253,.132,.763,4);
petal("crown","coral",[.168,.106,.243],.34,.081,.481,6);
petal("flame","apricot",[.113,.12,.207],.392,.079,.981,5);
nodes.center={kind:"sphere",segments:8,size:[.124,.192,.124],pivot:[0,.424,0],material:"nectar"};
const operations=[
  {op:"prefab.set",prefab_id:"lantern",component:"Interaction",value:{action:"Recolher",range_m:1.55}},
  {op:"forge.create",asset_id:"water_lily",recipe:{schema_version:1,materials,surfaces,nodes}}
];
for(let i=0;i<6;i++)for(const side of [-1,1]){
  const v=.83+.34*(1+Math.cos(3.1*i+side*.68))/2;
  operations.push({op:"entity.create",scene:"main",entity:{
    id:"iris_"+(side>0?"east":"west")+i,components:{
      Transform:{translation:[3.28*side,0,-8.32+i*2.47+side*.42],scale:[v,v,v]},
      Renderable:{asset:"water_lily"}
    }}});
}
writeFileSync("lanterns/design/flowers.json",JSON.stringify({schema_version:1,project_id:"lanterns",request_id:"water-lilies",expected_revision:revision,operations},null,2)+"\n");
