// Right-handed world, clip depth [0,1], top-left UVs. Linear lighting is
// encoded on write to the sRGB attachment.
struct Globals {
    camera: mat4x4f, inverse_camera: mat4x4f, light: mat4x4f,
    eye: vec4f, sun: vec4f, radiance: vec4f, forward: vec4f,
}
struct Surface {
    base: vec4f, emissive: vec4f,
    // metalness, roughness, normal map scale, occlusion strength
    factors: vec4f,
    // alpha cutoff (-1 for opaque), double-sided, blend
    flags: vec4f,
}
@group(0) @binding(0) var<uniform> frame: Globals;
@group(1) @binding(0) var<uniform> material: Surface;
@group(1) @binding(1) var albedo_map: texture_2d<f32>;
@group(1) @binding(2) var albedo_sampler: sampler;
@group(1) @binding(3) var mr_map: texture_2d<f32>;
@group(1) @binding(4) var mr_sampler: sampler;
@group(1) @binding(5) var normal_map: texture_2d<f32>;
@group(1) @binding(6) var normal_sampler: sampler;
@group(1) @binding(7) var ao_map: texture_2d<f32>;
@group(1) @binding(8) var ao_sampler: sampler;
@group(1) @binding(9) var glow_map: texture_2d<f32>;
@group(1) @binding(10) var glow_sampler: sampler;
@group(2) @binding(0) var sun_depth: texture_depth_2d;
@group(2) @binding(1) var depth_sampler: sampler_comparison;

struct MeshInput {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) tangent: vec4f,
    @location(3) uv: vec2f,
    @location(4) m0: vec4f,
    @location(5) m1: vec4f,
    @location(6) m2: vec4f,
    @location(7) m3: vec4f,
    @location(8) n0: vec4f,
    @location(9) n1: vec4f,
    @location(10) n2: vec4f,
    @location(11) id: u32,
}
struct LitVertex {
    @builtin(position) position: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) tangent: vec4f,
    @location(3) uv: vec2f,
    @location(4) @interpolate(flat) id: u32,
    @location(5) @interpolate(flat) handedness: f32,
}
struct ShadowVertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) handedness: f32,
}
struct SkyVertex {
    @builtin(position) position: vec4f,
    @location(0) clip: vec2f,
}
struct Output {
    @location(0) color: vec4f,
    @location(1) id: u32,
}

fn safe_unit(v: vec3f, fallback: vec3f) -> vec3f {
    let square = dot(v,v);
    return select(fallback, v * inverseSqrt(max(square,1e-12)), square>1e-12);
}

@vertex fn lit_vertex(i: MeshInput) -> LitVertex {
    let model = mat4x4f(i.m0,i.m1,i.m2,i.m3);
    let point = model*vec4f(i.position,1);
    let inverse_transpose = mat3x3f(i.n0.xyz,i.n1.xyz,i.n2.xyz);
    let normal = safe_unit(inverse_transpose*i.normal,vec3f(0,1,0));
    let t = (model*vec4f(i.tangent.xyz,0)).xyz;
    let axis = select(vec3f(0,1,0),vec3f(1,0,0),abs(normal.y)>0.98);
    let tangent = safe_unit(t-normal*dot(normal,t),normalize(cross(axis,normal)));
    let hand = i.n2.w;
    return LitVertex(frame.camera*point,point.xyz,normal,vec4f(tangent,i.tangent.w*hand),i.uv,i.id,hand);
}

@vertex fn shadow_vertex(i: MeshInput) -> ShadowVertex {
    let world = mat4x4f(i.m0,i.m1,i.m2,i.m3)*vec4f(i.position,1);
    return ShadowVertex(frame.light*world,i.uv,i.n2.w);
}

fn clip_surface(alpha:f32,front:bool) -> bool {
    return (!front && material.flags.y<0.5) || alpha<material.flags.x ||
           (material.flags.z>0.5 && alpha<=0.001);
}

@fragment fn shadow_fragment(v:ShadowVertex,@builtin(front_facing) facing:bool) {
    let alpha = textureSample(albedo_map,albedo_sampler,v.uv).a * material.base.a;
    if clip_surface(alpha, facing == (v.handedness>0.0)) { discard; }
}

// Nine hardware-filtered depth comparisons, fading at the light frustum edge.
fn visibility(world:vec3f, n_dot_l:f32) -> f32 {
    if frame.sun.w<0.5 || n_dot_l<=0.0 { return 1.0; }
    let clip = (frame.light*vec4f(world,1)).xyz;
    if clip.z<=0.0 || clip.z>=1.0 || any(abs(clip.xy)>=vec2f(1.0)) { return 1.0; }
    let uv = clip.xy*vec2f(0.5,-0.5)+vec2f(0.5);
    let step_uv = 1.25/vec2f(textureDimensions(sun_depth));
    let depth = clip.z - (0.000075 + (1.0-n_dot_l)*0.00022);
    var sum = 0.0;
    for (var j:i32=-1; j<=1; j++) {
        for (var i:i32=-1; i<=1; i++) {
            let sample_uv=uv+vec2f(f32(i),f32(j))*step_uv;
            sum += textureSampleCompareLevel(sun_depth,depth_sampler,sample_uv,depth);
        }
    }
    let edge = smoothstep(0.87,1.0,max(abs(clip.x),abs(clip.y)));
    return mix(sum/9.0,1.0,edge);
}

const HAZE = vec3f(0.83,0.77,0.63);
const ZENITH = vec3f(0.075,0.255,0.52);
const PI = 3.14159265;

fn soft_highlights(rgb: vec3f) -> vec3f {
    let x = max(rgb,vec3f(0));
    return clamp((x*(2.51*x+0.03))/(x*(2.43*x+0.59)+0.14),vec3f(0),vec3f(1));
}

fn fresnel(f0: vec3f, cosine:f32) -> vec3f {
    let x = 1.0-saturate(cosine);
    return f0+(vec3f(1)-f0)*x*x*x*x*x;
}

fn geometry_term(cosine:f32,k:f32) -> f32 {
    return cosine / (cosine*(1.0-k)+k);
}

@fragment fn lit_fragment(i:LitVertex,@builtin(front_facing) facing:bool) -> Output {
    let base = textureSample(albedo_map,albedo_sampler,i.uv) * material.base;
    let mr = textureSample(mr_map,mr_sampler,i.uv);
    let mapped = textureSample(normal_map,normal_sampler,i.uv).xyz*2.0-1.0;
    let occlusion = mix(1.0,textureSample(ao_map,ao_sampler,i.uv).r,material.factors.w);
    let emission = textureSample(glow_map,glow_sampler,i.uv).rgb*material.emissive.rgb;
    let front = facing == (i.handedness>0.0);
    if clip_surface(base.a,front) { discard; }

    let geometric = safe_unit(i.normal,vec3f(0,1,0));
    let t = safe_unit(i.tangent.xyz-geometric*dot(i.tangent.xyz,geometric),vec3f(1,0,0));
    let b = cross(geometric,t)*i.tangent.w;
    let local_normal = vec3f(mapped.xy*material.factors.z,mapped.z);
    let n = safe_unit(mat3x3f(t,b,geometric)*local_normal,geometric)*select(-1.0,1.0,front);
    let eye_ray = frame.eye.xyz-i.world;
    let v = select(safe_unit(eye_ray,-frame.forward.xyz),-frame.forward.xyz,frame.eye.w>0.5);
    let l = frame.sun.xyz;
    let h = safe_unit(v+l,n);
    let nl = saturate(dot(n,l));
    let nv = max(0.001,saturate(dot(n,v)));
    let nh = saturate(dot(n,h));

    // glTF metallic-roughness with GGX, Schlick Fresnel and Smith masking.
    let metallic = material.factors.x*mr.b;
    let roughness = clamp(material.factors.y*mr.g,0.065,1.0);
    let a = roughness*roughness;
    let a2 = a*a;
    let denom = nh*nh*(a2-1.0)+1.0;
    let d = a2 / max(1e-8, PI*denom*denom);
    let k = (roughness+1.0)*(roughness+1.0)*0.125;
    let g = geometry_term(nv,k)*geometry_term(nl,k);
    let f0 = mix(vec3f(0.04),base.rgb,metallic);
    let f = fresnel(f0,dot(v,h));
    let specular = d*g*f/max(4.0*nl*nv,0.001);
    let diffuse = (vec3f(1)-f)*(1.0-metallic)*base.rgb / PI;
    let sunlight = frame.radiance.xyz * vec3f(2.65,2.43,2.20);
    let direct = (diffuse+specular)*sunlight * nl * visibility(i.world,nl);

    // Hemisphere diffuse and a roughness-filtered sky reflection retain
    // readable colored shadows and metallic silhouettes in shadowed areas.
    let sky = mix(vec3f(0.163,0.110,0.081),vec3f(0.29,0.37,0.49),n.y*0.5+0.5);
    let r = reflect(-v,n);
    let env = mix(vec3f(0.105,0.073,0.051),mix(HAZE,ZENITH,saturate(r.y)),
                  smoothstep(-0.16-roughness*0.4,0.18+roughness*0.42,r.y));
    let reflection = fresnel(f0,nv) * env * (0.86-roughness*0.56);
    let ambient = (sky * base.rgb * (1.0-metallic) + reflection)*occlusion;
    let lit = direct + ambient + emission;
    let distance_m = max(0.0,length(eye_ray)-7.0);
    let fog = min(0.76,1.0-exp(-0.00067*distance_m*distance_m));
    let color = soft_highlights(mix(lit,HAZE,fog));
    return Output(vec4f(color,select(1.0,base.a,material.flags.z>0.5)),i.id);
}

@vertex fn sky_vertex(@builtin(vertex_index) index:u32) -> SkyVertex {
    let xy = array<vec2f,3>(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3))[index];
    return SkyVertex(vec4f(xy,1,1),xy);
}

fn hash2(p:vec2f) -> f32 {
    let a = fract(p.xyx*vec3f(0.1031,0.1030,0.0973));
    let b = a+dot(a,a.yzx+33.33);
    return fract((b.x+b.y)*b.z);
}

fn noise(p:vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let uv = f*f*(3.0-2.0*f);
    let low = mix(hash2(i),hash2(i+vec2f(1,0)),uv.x);
    let high = mix(hash2(i+vec2f(0,1)),hash2(i+vec2f(1,1)),uv.x);
    return mix(low,high,uv.y);
}

@fragment fn sky_fragment(p:SkyVertex) -> Output {
    let far_point = frame.inverse_camera*vec4f(p.clip,0.99,1);
    let ray = select(safe_unit(far_point.xyz/far_point.w-frame.eye.xyz,frame.forward.xyz),
                     frame.forward.xyz,frame.eye.w>0.5);
    let height = saturate(ray.y);
    let sky = mix(HAZE,ZENITH,sqrt(saturate(height*1.42)));
    let plane = ray.xz/(height+0.07)*vec2f(1.25,2.8);
    let vapor = noise(plane)*0.65+noise(plane*2.14)*0.25+noise(plane*4.67)*0.10;
    let cloud = smoothstep(0.54,0.74,vapor)*smoothstep(0.015,0.17,height)*0.55;
    let glow = saturate(dot(ray,frame.sun.xyz));
    let sun = frame.radiance.rgb * (0.32*pow(glow,12.0)+0.64*pow(glow,120.0)
                                  +3.0*smoothstep(0.99978,0.99993,glow));
    let color = mix(sky,vec3f(1.5,1.38,1.19),cloud)+sun;
    return Output(vec4f(soft_highlights(color),1.0),0u);
}
