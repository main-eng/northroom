// How a model's surfaces are lit (`draw`): three.js's physical material, as the stills were
// drawn with it until 2026-12-19 (`lights_physical_pars_fragment` and the chunks around it, at
// three.js 0.186), lit as the still page lit them: three lights, the studio's reflections at a
// fifth of their strength, and in place of the studio's diffuse light a soft light from all
// round, stronger from above. Colours are written sRGB-encoded into an 8-bit target and blended
// there, as WebGL blended them.

const PI: f32 = 3.141592653589793;
const RECIPROCAL_PI: f32 = 0.3183098861837907;
const RECIPROCAL_PI2: f32 = 0.15915494309189535;
const EPSILON: f32 = 1e-6;

struct Frame {
    model: mat4x4<f32>,
    turn: mat4x4<f32>,
    view_projection: mat4x4<f32>,
    // x and y scale, then x and y move, after projection (`look::Framing::cut`).
    cut: vec4<f32>,
    // The camera's place, and in w the last level of the studio's reflections.
    camera: vec4<f32>,
    light_directions: array<vec4<f32>, 3>,
    light_colours: array<vec4<f32>, 3>,
    // The reflections' strength, then the light from all round: its base and what it gains
    // facing up.
    ambience: vec4<f32>,
}

// The maps, in the order of `Material::maps`.
const BASE: u32 = 0u;
const METAL_ROUGH: u32 = 1u;
const NORMAL: u32 = 2u;
const OCCLUSION: u32 = 3u;
const EMISSIVE: u32 = 4u;

struct Material {
    base: vec4<f32>,
    // Emissive light in rgb.
    emissive: vec4<f32>,
    // Metallic, roughness, normal scale, occlusion strength.
    factors: vec4<f32>,
    // Alpha cutoff (below 0 for none), blended (1 or 0), unlit (1 or 0), the file's tangents
    // (1 or 0).
    alpha: vec4<f32>,
    // Specular colour in rgb, specular strength in w.
    specular: vec4<f32>,
    // Clearcoat, its roughness, the index of refraction.
    coat: vec4<f32>,
    // Sheen colour in rgb, its roughness in w.
    sheen: vec4<f32>,
    // For each map, two rows of its 2×3 transform; the first row's w is its set of texture
    // coordinates, the second's is 1 when the material has the map.
    maps: array<vec4<f32>, 10>,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var studio_map: texture_2d<f32>;
@group(0) @binding(2) var studio_sampler: sampler;
@group(0) @binding(3) var dfg_map: texture_2d<f32>;
@group(0) @binding(4) var dfg_sampler: sampler;

@group(1) @binding(0) var<uniform> material: Material;
@group(1) @binding(1) var base_map: texture_2d<f32>;
@group(1) @binding(2) var base_sampler: sampler;
@group(1) @binding(3) var metal_rough_map: texture_2d<f32>;
@group(1) @binding(4) var metal_rough_sampler: sampler;
@group(1) @binding(5) var normal_map: texture_2d<f32>;
@group(1) @binding(6) var normal_sampler: sampler;
@group(1) @binding(7) var occlusion_map: texture_2d<f32>;
@group(1) @binding(8) var occlusion_sampler: sampler;
@group(1) @binding(9) var emissive_map: texture_2d<f32>;
@group(1) @binding(10) var emissive_sampler: sampler;

struct Corner {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv0: vec2<f32>,
    @location(4) uv1: vec2<f32>,
    @location(5) colour: vec4<f32>,
}

struct Varying {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv0: vec2<f32>,
    @location(4) uv1: vec2<f32>,
    @location(5) colour: vec4<f32>,
}

@vertex
fn vertex(corner: Corner) -> Varying {
    var out: Varying;
    let world = frame.model * vec4<f32>(corner.position, 1.0);
    let clip = frame.view_projection * world;
    out.clip = vec4<f32>(clip.xy * frame.cut.xy + frame.cut.zw * clip.w, clip.z, clip.w);
    out.world = world.xyz;
    out.normal = (frame.turn * vec4<f32>(corner.normal, 0.0)).xyz;
    out.tangent = vec4<f32>((frame.turn * vec4<f32>(corner.tangent.xyz, 0.0)).xyz, corner.tangent.w);
    out.uv0 = corner.uv0;
    out.uv1 = corner.uv1;
    out.colour = corner.colour;
    return out;
}

fn pow2(x: f32) -> f32 {
    return x * x;
}

fn max3(v: vec3<f32>) -> f32 {
    return max(max(v.x, v.y), v.z);
}

fn uv_of(map: u32, point: Varying) -> vec2<f32> {
    let first = material.maps[map * 2u];
    let second = material.maps[map * 2u + 1u];
    let uv = select(point.uv0, point.uv1, first.w > 0.5);
    return vec2<f32>(dot(first.xy, uv) + first.z, dot(second.xy, uv) + second.z);
}

fn has(map: u32) -> bool {
    return material.maps[map * 2u + 1u].w > 0.5;
}

fn linear_to_srgb(value: vec3<f32>) -> vec3<f32> {
    let low = value * 12.92;
    let high = pow(max(value, vec3<f32>(0.0)), vec3<f32>(0.41666)) * 1.055 - vec3<f32>(0.055);
    return select(high, low, value <= vec3<f32>(0.0031308));
}

fn f_schlick(f0: vec3<f32>, f90: f32, dot_vh: f32) -> vec3<f32> {
    let fresnel = exp2((-5.55473 * dot_vh - 6.98316) * dot_vh);
    return f0 * (1.0 - fresnel) + f90 * fresnel;
}

fn v_ggx_smith_correlated(alpha: f32, dot_nl: f32, dot_nv: f32) -> f32 {
    let a2 = pow2(alpha);
    let gv = dot_nl * sqrt(a2 + (1.0 - a2) * pow2(dot_nv));
    let gl = dot_nv * sqrt(a2 + (1.0 - a2) * pow2(dot_nl));
    return 0.5 / max(gv + gl, EPSILON);
}

fn d_ggx(alpha: f32, dot_nh: f32) -> f32 {
    let a2 = pow2(alpha);
    let denominator = pow2(dot_nh) * (a2 - 1.0) + 1.0;
    return RECIPROCAL_PI * a2 / pow2(denominator);
}

fn brdf_ggx(l: vec3<f32>, v: vec3<f32>, n: vec3<f32>, f0: vec3<f32>, f90: f32, roughness: f32) -> vec3<f32> {
    let alpha = pow2(roughness);
    let h = normalize(l + v);
    let dot_nl = saturate(dot(n, l));
    let dot_nv = saturate(dot(n, v));
    let dot_nh = saturate(dot(n, h));
    let dot_vh = saturate(dot(v, h));
    return f_schlick(f0, f90, dot_vh) * (v_ggx_smith_correlated(alpha, dot_nl, dot_nv) * d_ggx(alpha, dot_nh));
}

fn d_charlie(roughness: f32, dot_nh: f32) -> f32 {
    let alpha = pow2(roughness);
    let inverse = 1.0 / alpha;
    let sin2h = max(1.0 - dot_nh * dot_nh, 0.0078125);
    return (2.0 + inverse) * pow(sin2h, inverse * 0.5) / (2.0 * PI);
}

fn v_neubelt(dot_nv: f32, dot_nl: f32) -> f32 {
    return saturate(1.0 / (4.0 * (dot_nl + dot_nv - dot_nl * dot_nv)));
}

fn ibl_sheen_brdf(n: vec3<f32>, v: vec3<f32>, roughness: f32) -> f32 {
    let dot_nv = saturate(dot(n, v));
    let r2 = roughness * roughness;
    let r_inverse = 1.0 / (roughness + 0.1);
    let a = -1.9362 + 1.0678 * roughness + 0.4573 * r2 - 0.8469 * r_inverse;
    let b = -0.6014 + 0.5538 * roughness - 0.4670 * r2 - 0.1255 * r_inverse;
    return saturate(exp(a * dot_nv + b));
}

// The studio's light from `direction`, blurred as a surface of `roughness` reflects it.
fn studio(direction: vec3<f32>, roughness: f32) -> vec3<f32> {
    let d = normalize(direction);
    let u = atan2(d.z, d.x) * RECIPROCAL_PI2 + 0.5;
    let v = 0.5 - asin(clamp(d.y, -1.0, 1.0)) * RECIPROCAL_PI;
    return textureSampleLevel(studio_map, studio_sampler, vec2<f32>(u, v), roughness * frame.camera.w).rgb;
}

fn ibl_radiance(v: vec3<f32>, n: vec3<f32>, roughness: f32) -> vec3<f32> {
    let reflected = normalize(mix(reflect(-v, n), n, pow2(pow2(roughness))));
    return studio(reflected, roughness) * frame.ambience.x;
}

struct Scattering {
    single: vec3<f32>,
    multiple: vec3<f32>,
}

fn multiscattering(dfg: vec2<f32>, specular: vec3<f32>, f90: f32) -> Scattering {
    let fss_ess = specular * dfg.x + f90 * dfg.y;
    let ess = dfg.x + dfg.y;
    let ems = 1.0 - ess;
    let favg = specular + (1.0 - specular) * 0.047619;
    let fms = fss_ess * favg / (1.0 - ems * favg);
    return Scattering(fss_ess, fms * ems);
}

// Three.js's tangent frame from screen derivatives, for a normal map without the file's
// tangents. WebGPU's y runs down the screen where WebGL's runs up, so its derivatives in y are
// turned round to give WebGL's frame.
fn tangent_frame(eye: vec3<f32>, n: vec3<f32>, uv: vec2<f32>) -> mat3x3<f32> {
    let q0 = dpdx(eye);
    let q1 = -dpdy(eye);
    let st0 = dpdx(uv);
    let st1 = -dpdy(uv);
    let q1perp = cross(q1, n);
    let q0perp = cross(n, q0);
    let t = q1perp * st0.x + q0perp * st1.x;
    let b = q1perp * st0.y + q0perp * st1.y;
    let det = max(dot(t, t), dot(b, b));
    let scale = select(inverseSqrt(det), 0.0, det == 0.0);
    return mat3x3<f32>(t * scale, b * scale, n);
}

struct Lit {
    direct_diffuse: vec3<f32>,
    direct_specular: vec3<f32>,
    coat_direct: vec3<f32>,
    sheen_direct: vec3<f32>,
}

struct Surface {
    normal: vec3<f32>,
    coat_normal: vec3<f32>,
    view: vec3<f32>,
    diffuse: vec3<f32>,
    contribution: vec3<f32>,
    specular: vec3<f32>,
    blended: vec3<f32>,
    f90: f32,
    roughness: f32,
    metallic: f32,
    coat: f32,
    coat_roughness: f32,
    sheen: vec3<f32>,
    sheen_roughness: f32,
    compensation: vec3<f32>,
}

fn light_directly(s: Surface, l: vec3<f32>, colour: vec3<f32>, lit: ptr<function, Lit>) {
    var irradiance = saturate(dot(s.normal, l)) * colour;
    let coat_irradiance = saturate(dot(s.coat_normal, l)) * colour;
    (*lit).coat_direct += coat_irradiance * brdf_ggx(l, s.view, s.coat_normal, vec3<f32>(0.04), 1.0, s.coat_roughness);
    let h = normalize(l + s.view);
    let dot_nh = saturate(dot(s.normal, h));
    (*lit).sheen_direct += irradiance * s.sheen * (d_charlie(s.sheen_roughness, dot_nh) * v_neubelt(saturate(dot(s.normal, s.view)), saturate(dot(s.normal, l))));
    let albedo_v = ibl_sheen_brdf(s.normal, s.view, s.sheen_roughness);
    let albedo_l = ibl_sheen_brdf(s.normal, l, s.sheen_roughness);
    irradiance *= 1.0 - max3(s.sheen) * max(albedo_v, albedo_l);
    (*lit).direct_specular += irradiance * brdf_ggx(l, s.view, s.normal, s.blended, s.f90, s.roughness) * s.compensation;
    let fresnel = f_schlick(s.specular, s.f90, saturate(dot(s.view, h)));
    (*lit).direct_diffuse += irradiance * RECIPROCAL_PI * s.contribution * (1.0 - fresnel);
}

@fragment
fn fragment(point: Varying, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    // Every texture is read and every derivative taken before anything is discarded, where
    // the whole quad still runs.
    let base_texel = textureSample(base_map, base_sampler, uv_of(BASE, point));
    let metal_rough_texel = textureSample(metal_rough_map, metal_rough_sampler, uv_of(METAL_ROUGH, point));
    let normal_texel = textureSample(normal_map, normal_sampler, uv_of(NORMAL, point));
    let occlusion_texel = textureSample(occlusion_map, occlusion_sampler, uv_of(OCCLUSION, point));
    let emissive_texel = textureSample(emissive_map, emissive_sampler, uv_of(EMISSIVE, point));
    let eye = point.world - frame.camera.xyz;
    let face = select(-1.0, 1.0, front);
    let smooth_normal = normalize(point.normal) * face;
    let derived = tangent_frame(eye, smooth_normal, uv_of(NORMAL, point));
    let spread = max(abs(dpdx(smooth_normal)), abs(dpdy(smooth_normal)));
    let geometry_roughness = max3(spread);

    var base = material.base * point.colour;
    if has(BASE) {
        base *= base_texel;
    }
    let blended = material.alpha.y > 0.5;
    let alpha = select(1.0, base.a, blended);
    if material.alpha.z > 0.5 {
        if base.a < material.alpha.x {
            discard;
        }
        return vec4<f32>(linear_to_srgb(base.rgb), alpha);
    }

    var metallic = material.factors.x;
    var roughness = material.factors.y;
    if has(METAL_ROUGH) {
        roughness *= metal_rough_texel.g;
        metallic *= metal_rough_texel.b;
    }

    var normal = smooth_normal;
    if has(NORMAL) {
        // A face seen from behind turns its frame over with its normal.
        var frame3 = mat3x3<f32>(derived[0] * face, derived[1] * face, derived[2]);
        var scale = vec2<f32>(material.factors.z, -material.factors.z);
        if material.alpha.w > 0.5 {
            let t = normalize(point.tangent.xyz);
            let b = normalize(cross(normalize(point.normal), t) * point.tangent.w);
            frame3 = mat3x3<f32>(t * face, b * face, smooth_normal);
            scale = vec2<f32>(material.factors.z);
        }
        var mapped = normal_texel.xyz * 2.0 - 1.0;
        mapped = vec3<f32>(mapped.xy * scale, mapped.z);
        normal = normalize(frame3 * mapped);
    }

    var s: Surface;
    s.normal = normal;
    s.coat_normal = smooth_normal;
    s.view = normalize(-eye);
    s.metallic = metallic;
    s.diffuse = base.rgb;
    s.contribution = base.rgb * (1.0 - metallic);
    s.roughness = min(max(roughness, 0.0525) + geometry_roughness, 1.0);
    let ior = material.coat.z;
    s.f90 = mix(material.specular.w, 1.0, metallic);
    s.specular = min(pow2((ior - 1.0) / (ior + 1.0)) * material.specular.rgb, vec3<f32>(1.0)) * material.specular.w;
    s.blended = mix(s.specular, base.rgb, metallic);
    s.coat = saturate(material.coat.x);
    s.coat_roughness = min(max(material.coat.y, 0.0525) + geometry_roughness, 1.0);
    s.sheen = material.sheen.rgb;
    s.sheen_roughness = clamp(material.sheen.w, 0.0001, 1.0);

    let dot_nv = saturate(dot(s.normal, s.view));
    let dfg = textureSampleLevel(dfg_map, dfg_sampler, vec2<f32>(s.roughness, dot_nv), 0.0).rg;
    s.compensation = 1.0 + s.blended * (1.0 / (dfg.x + dfg.y) - 1.0);

    var lit: Lit;
    lit.direct_diffuse = vec3<f32>(0.0);
    lit.direct_specular = vec3<f32>(0.0);
    lit.coat_direct = vec3<f32>(0.0);
    lit.sheen_direct = vec3<f32>(0.0);
    for (var light = 0; light < 3; light++) {
        light_directly(s, frame.light_directions[light].xyz, frame.light_colours[light].rgb, &lit);
    }

    // The light from all round, as diffuse light only.
    let ambient = vec3<f32>(PI * (frame.ambience.y + frame.ambience.z * max(s.normal.y, 0.0)));
    let dielectric = multiscattering(dfg, s.specular, s.f90);
    let sheen_albedo = ibl_sheen_brdf(s.normal, s.view, s.sheen_roughness);
    let sheen_kept = 1.0 - max3(s.sheen) * sheen_albedo;
    var indirect_diffuse = ambient * RECIPROCAL_PI * s.contribution * (1.0 - dielectric.single - dielectric.multiple) * sheen_kept;
    var sheen_indirect = ambient * s.sheen * sheen_albedo * RECIPROCAL_PI;

    // The studio's reflections; it lights nothing diffusely.
    let ibl_irradiance = PI * studio(s.normal, 1.0) * frame.ambience.x;
    let radiance = ibl_radiance(s.view, s.normal, s.roughness);
    let coat_dot_nv = saturate(dot(s.coat_normal, s.view));
    let coat_dfg = textureSampleLevel(dfg_map, dfg_sampler, vec2<f32>(s.coat_roughness, coat_dot_nv), 0.0).rg;
    var coat_indirect = ibl_radiance(s.view, s.coat_normal, s.coat_roughness) * (vec3<f32>(0.04) * coat_dfg.x + coat_dfg.y);
    sheen_indirect += ibl_irradiance * s.sheen * sheen_albedo * RECIPROCAL_PI;
    let metal = multiscattering(dfg, s.diffuse, s.f90);
    let single = mix(dielectric.single, metal.single, s.metallic);
    let multiple = mix(dielectric.multiple, metal.multiple, s.metallic);
    var indirect_specular = (radiance * single + multiple * ibl_irradiance * RECIPROCAL_PI) * sheen_kept;

    if has(OCCLUSION) {
        let occlusion = (occlusion_texel.r - 1.0) * material.factors.w + 1.0;
        indirect_diffuse *= occlusion;
        coat_indirect *= occlusion;
        sheen_indirect *= occlusion;
        indirect_specular *= saturate(pow(dot_nv + occlusion, exp2(-16.0 * s.roughness - 1.0)) - 1.0 + occlusion);
    }

    var emissive = material.emissive.rgb;
    if has(EMISSIVE) {
        emissive *= emissive_texel.rgb;
    }
    var outgoing = lit.direct_diffuse + indirect_diffuse + lit.direct_specular + indirect_specular + emissive;
    outgoing += lit.sheen_direct + sheen_indirect;
    let coat_fresnel = f_schlick(vec3<f32>(0.04), 1.0, coat_dot_nv);
    outgoing = outgoing * (1.0 - s.coat * coat_fresnel) + (lit.coat_direct + coat_indirect) * s.coat;

    if base.a < material.alpha.x {
        discard;
    }
    return vec4<f32>(linear_to_srgb(outgoing), alpha);
}
