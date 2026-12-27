struct Surface {
    @builtin(position) position: vec4f,
    @location(0) normal: vec3f,
    @location(1) base: vec4f,
    @location(2) factors: vec2f,
}
@group(0) @binding(0) var<uniform> camera: vec4f;

@vertex
fn vertex(@location(0) ndc: vec3f, @location(1) normal: vec3f,
          @location(2) base: vec4f, @location(3) factors: vec2f) -> Surface {
    return Surface(vec4f(ndc, 1.0), normal, base, factors);
}

// GGX normal distribution, Smith masking and Schlick Fresnel.
// All radiance is linear until the store to the sRGB attachment.
fn direct(n: vec3f, v: vec3f, l: vec3f, base: vec3f,
          metal: f32, rough: f32) -> vec3f {
    let nl = max(dot(n, l), 0.0);
    if nl == 0.0 { return vec3f(0.0); }
    let nv = max(dot(n, v), 0.0001);
    let h = (v+l) * inverseSqrt(max(dot(v+l,v+l), 1e-8));
    let nh = saturate(dot(n,h));
    let vh = saturate(dot(v,h));
    let a2 = rough*rough*rough*rough;
    let den = nh*nh*(a2-1.0)+1.0;
    let distribution = a2 / (3.14159265*den*den);
    let smith = 0.5 / max(nl*sqrt(nv*nv*(1.0-a2)+a2)
                              + nv*sqrt(nl*nl*(1.0-a2)+a2), 1e-6);
    let f0 = mix(vec3f(0.04), base, metal);
    let fresnel = f0 + (1.0-f0)*pow(1.0-vh,5.0);
    let diffuse = base * (1.0-metal) * (1.0-fresnel) / 3.14159265;
    return (diffuse + fresnel*distribution*smith) * nl;
}

@fragment
fn fragment(input: Surface) -> @location(0) vec4f {
    if input.base.a <= 0.0 { discard; }
    let v = normalize(camera.xyz);
    var n = input.normal * inverseSqrt(max(dot(input.normal,input.normal),1e-8));
    if dot(n,v) < 0.0 { n = -n; }
    let metal = input.factors.x;
    let rough = max(input.factors.y, 0.075);
    let base = input.base.rgb;
    let key = normalize(vec3f(-0.33,0.78,0.56));
    let rim = normalize(vec3f(0.85,0.27,-0.45));
    var radiance = base * mix(vec3f(0.09,0.07,0.07),vec3f(0.32,0.38,0.45),0.5+0.5*n.y);
    radiance += vec3f(3.5,3.25,2.95) * direct(n,v,key,base,metal,rough);
    radiance += vec3f(1.45,1.8,2.2) * direct(n,v,rim,base,metal,rough);
    return vec4f(radiance / (1.0 + radiance), input.base.a);
}
