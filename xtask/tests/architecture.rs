use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

// Use package ids rather than import names so renaming a dependency never
// bypasses the boundary, even for a transitive or optional dependency.
type Graph<'a> = BTreeMap<&'a str, Vec<&'a str>>;

fn visit<'a>(
    graph: &Graph<'a>,
    id: &'a str,
    path: &mut Vec<&'a str>,
    seen: &mut BTreeSet<&'a str>,
) {
    assert!(!path.contains(&id), "cycle: {path:?} -> {id}");
    if seen.insert(id) {
        path.push(id);
        for next in &graph[id] {
            visit(graph, next, path, seen);
        }
        path.pop();
    }
}

#[test]
fn production_dependencies_are_acyclic_and_separate_authoring_from_runtime() {
    let output = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--format-version=1",
            "--all-features",
            "--locked",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: Value = serde_json::from_slice(&output.stdout).unwrap();
    let names: BTreeMap<_, _> = metadata["packages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|pkg| (pkg["id"].as_str().unwrap(), pkg["name"].as_str().unwrap()))
        .collect();
    let graph: Graph = metadata["resolve"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| {
            let deps = node["deps"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|dep| {
                    dep["dep_kinds"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|kind| kind["kind"] != "dev")
                })
                .map(|dep| dep["pkg"].as_str().unwrap())
                .collect();
            (node["id"].as_str().unwrap(), deps)
        })
        .collect();

    for member in metadata["workspace_members"].as_array().unwrap() {
        let id = member.as_str().unwrap();
        let package = names[id];
        let mut reachable = BTreeSet::new();
        visit(&graph, id, &mut Vec::new(), &mut reachable);
        reachable.remove(id);
        for other in reachable {
            let dep = names[other];
            if package != "xtask" {
                assert!(
                    !matches!(dep, "ronin-fixtures" | "xtask"),
                    "{package} pulls development crate {dep}"
                );
            }
            match package {
                "ronin-asset" => assert!(
                    !dep.starts_with("ronin-")
                        && !matches!(
                            dep,
                            "bevy_ecs"
                                | "hecs"
                                | "gltf"
                                | "gltf-json"
                                | "wgpu"
                                | "winit"
                                | "tokio"
                                | "async-std"
                                | "rapier3d"
                                | "image"
                        ),
                    "asset contract pulls {dep}"
                ),
                "ronin-preview" | "ronin-asset-io" => assert!(
                    !dep.starts_with("ronin-") || dep == "ronin-asset",
                    "{package} pulls {dep}"
                ),
                "ronin-fixtures" => {
                    assert!(!dep.starts_with("ronin-"), "generator depends on {dep}")
                }
                _ => {}
            }
        }
    }
}
