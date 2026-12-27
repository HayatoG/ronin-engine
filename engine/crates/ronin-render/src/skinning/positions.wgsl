// Every input position belongs to one posed primitive. The two half-open
// ranges index its morph targets and JOINTS_n/WEIGHTS_n streams respectively.
struct Vertex {
    base: vec4f,
    ranges: vec4u,
}
struct Influences {
    indices: vec4u,
    weights: vec4f,
}
struct Joint {
    inverse_bind: mat4x4f,
    node: vec4u,
}
struct Node {
    local: mat4x4f,
    parent: vec4u,
}
@group(0) @binding(0) var<storage,read> source: array<Vertex>;
@group(0) @binding(1) var<storage,read> morphs: array<vec4f>;
@group(0) @binding(2) var<storage,read> sets: array<Influences>;
@group(0) @binding(3) var<storage,read> joints: array<Joint>;
@group(0) @binding(4) var<storage,read> nodes: array<Node>;
@group(0) @binding(5) var<storage,read_write> output_positions: array<vec4f>;

// Follow the validated parent chain from bind space outwards. Rigid
// accessories use one identity bind on their own node.
fn transform(joint: u32, point: vec4f) -> vec3f {
    var result = joints[joint].inverse_bind * point;
    var cursor = joints[joint].node.x;
    while cursor < arrayLength(&nodes) {
        result = nodes[cursor].local * result;
        cursor = nodes[cursor].parent.x;
    }
    return result.xyz;
}

@compute @workgroup_size(64)
fn skin(@builtin(global_invocation_id) thread: vec3u) {
    let index = thread.x;
    if index >= arrayLength(&source) { return; }
    let vertex = source[index];
    var local = vertex.base.xyz;
    for (var i=vertex.ranges.x; i<vertex.ranges.y; i++) {
        local += morphs[i].xyz * morphs[i].w;
    }
    var position = vec3f(0.0);
    for (var i=vertex.ranges.z; i<vertex.ranges.w; i++) {
        let influences = sets[i];
        for (var k=0u; k<4u; k++) {
            let weight = influences.weights[k];
            if weight != 0.0 {
                position += transform(influences.indices[k],vec4f(local,1.0))*weight;
            }
        }
    }
    output_positions[index] = vec4f(position,1.0);
}
