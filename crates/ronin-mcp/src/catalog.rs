use serde_json::{Value, json};

// Static embedded resources also work in an isolated, offline installation.
pub const RESOURCES: &[(&str, &str, &str)] = &[
    (
        "ronin://schemas/manifest.v1.json",
        "Runtime manifest",
        include_str!("../../../schemas/manifest.v1.json"),
    ),
    (
        "ronin://schemas/bake.v1.json",
        "Game bake profile",
        include_str!("../../../schemas/bake.v1.json"),
    ),
    (
        "ronin://schemas/region.v1.json",
        "Bind-space vertex edits",
        include_str!("../../../schemas/region.v1.json"),
    ),
    (
        "ronin://schemas/report.v1.json",
        "Tool result envelope",
        include_str!("../../../schemas/report.v1.json"),
    ),
    (
        "ronin://schemas/edit.v1.json",
        "Rigid edit batch",
        include_str!("../../../schemas/edit.v1.json"),
    ),
    (
        "ronin://schemas/recipe-edit.v1.json",
        "Recipe edit batch",
        include_str!("../../../schemas/recipe-edit.v1.json"),
    ),
    (
        "ronin://schemas/recipe.v1.json",
        "Procedural recipe",
        include_str!("../../../schemas/recipe.v1.json"),
    ),
    (
        "ronin://schemas/forge.v1.json",
        "Imported project",
        include_str!("../../../schemas/forge.v1.json"),
    ),
    (
        "ronin://examples/chest.forge.json",
        "Modular chest recipe",
        include_str!("../../../examples/chest/chest.forge.json"),
    ),
];

pub fn tools() -> Vec<Value> {
    let path = json!({"type":"string","description":"Relative path under the server root.","minLength":1,"maxLength":4096});
    let obj = json!({"type":"object"});
    let batch = json!({"type":"object","description":"Inline typed batch. Read ronin://schemas/edit.v1.json or ronin://schemas/recipe-edit.v1.json."});
    let edit = json!({"project":path,"batch":batch});
    let pair = json!({"input":path,"out":path});
    let spec = |name: &str, desc: &str, props: Value, required: &[&str]| {
        json!({
            "name":name,"description":desc,
            "inputSchema":{"type":"object","properties":props,"required":required,"additionalProperties":false}
        })
    };
    vec![
        spec(
            "forge_bake",
            "Publish a runtime GLB, manifest and report under a new directory.",
            json!({"input":path,"profile":{"type":"string","enum":["game-static","game-character"]},"out":path}),
            &["input", "profile", "out"],
        ),
        spec(
            "forge_edit_region",
            "Edit skinned bind positions. Read ronin://schemas/region.v1.json.",
            json!({"input":path,"edit":obj,"out":path}),
            &["input", "edit", "out"],
        ),
        spec(
            "forge_capabilities",
            "Discover commands and limits.",
            json!({}),
            &[],
        ),
        spec(
            "forge_inspect",
            "Inspect GLB, imported project or recipe. Filter by parent ID and page through nodes.",
            json!({
                "input":path,"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":256},
                "parent":{"type":"string"},"eligible_only":{"type":"boolean"}
            }),
            &["input"],
        ),
        spec(
            "forge_import",
            "Preserve a GLB in a new .forge.json project.",
            pair.clone(),
            &["input", "out"],
        ),
        spec(
            "forge_plan",
            "Check a proposed edit without publishing.",
            edit.clone(),
            &["project", "batch"],
        ),
        spec(
            "forge_apply",
            "Apply a batch against the expected revision.",
            edit,
            &["project", "batch"],
        ),
        spec(
            "forge_create",
            "Create a new project from an inline recipe. Read ronin://schemas/recipe.v1.json.",
            json!({"recipe":obj,"out":path}),
            &["recipe", "out"],
        ),
        spec(
            "forge_select",
            "Measure selected faces and area of a recipe part.",
            json!({"input":path,"part":{"type":"string"},"selection":obj}),
            &["input", "part", "selection"],
        ),
        spec(
            "forge_build",
            "Build a recipe as a new GLB.",
            pair,
            &["input", "out"],
        ),
        spec(
            "forge_export",
            "Export a validated revision to a new GLB.",
            json!({"project":path,"policy":{"type":"string","enum":["exact","strict"]},"out":path}),
            &["project", "policy", "out"],
        ),
        spec(
            "forge_verify",
            "Compare two GLBs against the original edit batch.",
            json!({"before":path,"after":path,"batch":batch}),
            &["before", "after", "batch"],
        ),
        spec(
            "forge_preview",
            "Render CPU views of a GLB under a new output directory. Optional thumbnail of the first view.",
            json!({
                "input":path,"out":path,"size":{"type":"integer","minimum":32,"maximum":2048},"thumbnail":{"type":"boolean"},
                "views":{"type":"array","items":{"type":"string","enum":["front","side","top","iso"]},"minItems":1,"maxItems":4,"uniqueItems":true}
            }),
            &["input", "out"],
        ),
    ]
}
