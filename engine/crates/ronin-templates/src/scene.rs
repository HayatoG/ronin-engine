use super::*;

fn third_person(start_z: i32) -> Vec<Value> {
    vec![
        json!({"id":"player","components":{
            "Transform":{"translation":[0,0,start_z]},"Tag":{"value":"player"},
            "Collider":{"source":"capsule"},"RigidBody":{"kind":"kinematic"}
        }}),
        json!({"id":"player_camera","components":{
            "Transform":{"translation":[0,2.5,start_z+4]},
            "Camera":{"follow":"player","fov_deg":60}
        }}),
        json!({"id":"sun","components":{
            "Transform":{"rotation_xyzw":[-0.38268343,0,0,0.92387953]},
            "Light":{"color":[1,0.95,0.86],"intensity":1.25}
        }}),
    ]
}

fn scene(root: &Path, id: &str, entities: Vec<Value>) -> Result<()> {
    write_json(
        root,
        &format!("scenes/{id}.scene.json"),
        &json!({
            "schema_version":1,"scene_id":id,"entities":entities
        }),
    )
}

pub(super) fn generic(root: &Path, controller: bool) -> Result<()> {
    scene(
        root,
        "main",
        if controller { third_person(0) } else { vec![] },
    )
}

pub(super) fn courtyard(root: &Path) -> Result<()> {
    write_json(
        root,
        "prefabs/chest.prefab.json",
        &json!({
            "schema_version":1,"prefab_id":"chest","components":{
                "Tag":{"value":"chest"},"Collider":{"source":"asset"},
                "Animator":{"clip":"open","autoplay":false},
                "Interaction":{"action":"open","range_m":1.25}
            }
        }),
    )?;
    write_json(
        root,
        "prefabs/chest_oak.prefab.json",
        &json!({
            "schema_version":1,"prefab_id":"chest_oak","extends":"chest","components":{
                "Renderable":{"asset":"chest_oak"},"Interaction":{"range_m":1.5}
            }
        }),
    )?;
    write_json(
        root,
        "prefabs/wall.prefab.json",
        &json!({
            "schema_version":1,"prefab_id":"wall","components":{
                "Tag":{"value":"wall"},"Renderable":{"asset":"wall"},"Collider":{"source":"asset"}
            }
        }),
    )?;
    for id in ["courtyard", "narrow_gate", "locked_gate"] {
        let locked = id == "locked_gate";
        let gate = if id == "narrow_gate" {
            "narrow"
        } else {
            "gate_frame"
        };
        let mut entities = third_person(if locked { 1 } else { 4 });
        entities[0]["components"]["Renderable"] = json!({"asset":"ronin"});
        entities[0]["components"]["Transform"]["rotation_xyzw"] = json!([0, 1, 0, 0]);
        entities[0]["components"]["Animator"] = json!({"clip":"idle","autoplay":false});
        if !locked {
            entities.push(json!({"id":"key","components":{
                "Transform":{"translation":[0,0,2]},"Tag":{"value":"key"},
                "Renderable":{"asset":"key"},"Interaction":{"action":"pickup","range_m":1.5}
            }}));
        }
        entities.extend([
            json!({"id":"garden","components":{
                "Transform":{"translation":[0,0,0]},"Renderable":{"asset":"garden"}
            }}),
            json!({"id":"ground","components":{
                "Transform":{"translation":[0,0,0]},"Renderable":{"asset":"floor"},
                "Collider":{"source":"asset"}
            }}),
            json!({"id":"wall_left","prefab":"wall","components":{
                "Transform":{"translation":[-3.32,0,0]}
            }}),
            json!({"id":"wall_right","prefab":"wall","components":{
                "Transform":{"translation":[3.32,0,0]},"Tag":{"value":"east_wall"}
            }}),
            json!({"id":"gate_frame","components":{
                "Transform":{"translation":[0,0,0]},"Tag":{"value":"gate"},
                "Renderable":{"asset":gate},"Collider":{"source":"asset"},
                "RigidBody":{"kind":"kinematic"},"Animator":{"clip":"open","autoplay":false},
                "Interaction":{"action":"open","range_m":1.5}
            }}),
            json!({"id":"reward_chest","prefab":"chest_oak","components":{
                "Transform":{"translation":[0,0,-6]}
            }}),
            json!({"id":"altar","components":{
                "Transform":{"translation":[3,0,-6]},"Tag":{"value":"altar"},
                "Renderable":{"asset":"altar"},"Collider":{"source":"asset"},
                "Interaction":{"action":"offer","range_m":1.5}
            }}),
        ]);
        scene(root, id, entities)?;
    }
    Ok(())
}
