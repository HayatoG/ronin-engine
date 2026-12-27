use anyhow::Result;
use std::path::Path;
use glam::{Mat4,Vec3,Quat};
use ronin_forge::{animation,model::{Builder,recipe}};
use ronin_asset::{Clip,Node,Influences};

#[test]
fn open_about_own_pivot_without_drift()->Result<()>{
    for (file,id,angle) in [("chest/chest","lid",-100f32),("door/door","gate",90.),("door/narrow","gate",90.)]{
        let r=recipe(Path::new(&format!("../../examples/{file}.forge.json")))?;
        let b=Builder::default().build(&r)?;
        let idx=b.nodes.iter().position(|n|n.id==id).unwrap();
        let data=ronin_gltf::encode(&b)?;
        let (doc,raw)=ronin_gltf::borrowed(&data)?;
        for t in [0.,0.5,1.]{
            let nodes=b.sample(0,t)?;
            let matrices=b.world_matrices(&nodes)?;
            let expected=if id=="lid"{Quat::from_rotation_x((t*angle).to_radians())}else{Quat::from_rotation_y((t*angle).to_radians())};
            assert!(Quat::from_array(nodes[idx].rotation).dot(expected).abs()>0.999999);
            assert_eq!(nodes[idx].translation,b.nodes[idx].translation);
            let reference=ronin_verify::pose(&doc,raw.bin,Some(0),t)?;
            assert_eq!(reference.pivots[idx],nodes[idx].translation);
            let m=Mat4::from_cols_array(&matrices[idx]);
            let mesh=&b.meshes[nodes[idx].mesh.unwrap()];
            for (p,q) in mesh.primitives[0].positions.iter().zip(&reference.vertices[idx]){
                assert!(m.transform_point3((*p).into()).distance((*q).into())<1e-5);
            }
        }
    }
    Ok(())
}

#[test]
fn accessory_follows_joint_and_keeps_its_mesh()->Result<()>{
    let mut b=Builder::default().build(&recipe(Path::new("../../examples/plate/plate.forge.json"))?)?;
    let i=b.nodes.iter().position(|n|n.id=="plate").unwrap();
    let accessory=b.nodes.iter().position(|n|n.id=="copy").unwrap();
    let mut rigid=b.meshes[0].clone();
    rigid.id="charm".into();
    b.nodes[accessory].mesh=Some(b.meshes.len());
    b.meshes.push(rigid);
    let root=b.nodes.len();
    b.nodes.push(Node{id:"arm".into(),..Default::default()});
    b.nodes.push(Node{id:"hand".into(),parent:Some(root),translation:[0.,1.,0.],..Default::default()});
    for p in &mut b.meshes[b.nodes[i].mesh.unwrap()].primitives{
        p.influences=vec![Influences{joints:vec![[1,0,0,0];p.positions.len()],weights:vec![[1.,0.,0.,0.];p.positions.len()]}];
    }
    b.clips.push(Clip::rotation("turn",root+1,vec![0.,1.],vec![Quat::IDENTITY.to_array(),Quat::from_rotation_y(std::f32::consts::FRAC_PI_2).to_array()]));
    let bound=animation::bind(&b,"plate","armature",&["arm","hand"])?;
    let attached=animation::attach(&bound,"copy","hand",[0.1,0.,0.])?;
    assert_eq!(attached.meshes,bound.meshes);
    let data=ronin_gltf::encode(&attached)?;
    let (doc,raw)=ronin_gltf::borrowed(&data)?;
    for t in [0.,0.5,1.]{
        let pose=ronin_verify::pose(&doc,raw.bin,Some(0),t)?;
        let expected=Vec3::Y+Quat::from_rotation_y(t*std::f32::consts::FRAC_PI_2)*Vec3::X*0.1;
        assert!(Vec3::from_array(pose.pivots[accessory]).distance(expected)<1e-5);
    }
    Ok(())
}
