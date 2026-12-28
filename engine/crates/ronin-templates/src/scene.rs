use super::*;

fn third_person(start_z: i32) -> Vec<Value> {
    vec![
        json!({"id":"player","components":{
            "Transform":{"translation":[0,0,start_z],"rotation_xyzw":[0,1,0,0]},"Tag":{"value":"player"},
            "Renderable":{"asset":"ronin"},"Animator":{"clip":"idle","autoplay":false},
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

fn environment() -> [Value; 2] {
    [
        json!({"id":"garden","components":{
            "Transform":{"translation":[0,0,0]},"Renderable":{"asset":"garden"}
        }}),
        json!({"id":"ground","components":{
            "Transform":{"translation":[0,0,0]},"Renderable":{"asset":"floor"},
            "Collider":{"source":"asset"},"Surface":{}
        }}),
    ]
}

pub(super) fn generic(root: &Path, controller: bool) -> Result<()> {
    let mut entities = Vec::new();
    if controller {
        entities = third_person(3);
        entities.extend(environment());
    }
    scene(root, "main", entities)
}

pub(super) fn courtyard(root: &Path) -> Result<()> {
    // Keep prefab inheritance and passage geometry identical to the playable example.
    macro_rules! install {
        ($($path:literal),+) => {
            $(fs::write(root.join($path), include_bytes!(concat!("../../../examples/courtyard/", $path)))?;)+
        };
    }
    install!(
        "prefabs/chest.prefab.json",
        "prefabs/chest_oak.prefab.json",
        "prefabs/wall.prefab.json",
        "scenes/courtyard.scene.json",
        "scenes/narrow_gate.scene.json",
        "scenes/locked_gate.scene.json"
    );
    Ok(())
}
