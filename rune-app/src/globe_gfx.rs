//! Real depth-buffered 3D `wgpu` Biosphere Engine embedded inside Rune's render pass
//! via `rune::compose::Compositor` at `rune::effect(GLOBE_SLOT)`.
//!
//! Two seamless modes powered by real `Depth32Float` 3D pipelines (zero satellite streaming!):
//!   1. **Orbital 3D Earth:** Displaced 144x72 WGS84 sphere textured with crisp embedded
//!      Natural Earth 50m + AWS Terrarium z=3 physical relief (`earth_atlas.png` + `earth_height.png`)
//!      plus 3D surface-normal hexagonal sanctuary pine beacons & flickering wildfire cones.
//!   2. **Local Sanctuary 3D Diorama:** 37-hex sculpted real-elevation terrain cluster (`LocalDemGrid`)
//!      with shimmering tidal rivers/channels, wooden wildlife corridor bridges, 300-500+ faceted
//!      low-poly 3D biome trees (gentle wind sway), solar acoustic guard pods, and wildfire fronts.

use std::collections::HashMap;
use std::f32::consts::PI;

use bytemuck::{Pod, Zeroable};
use rune::compose::{Compositor, DeviceKey, Frame};
use rune_codecs::DecodeLimits;

use crate::mesh_gen::{self, DioramaHexMeta, GlobeVertex, SceneVertex};

pub const GLOBE_SLOT: u32 = 42;

const EARTH_ATLAS_PNG: &[u8] = include_bytes!("../assets/earth_atlas.png");
const EARTH_HEIGHT_PNG: &[u8] = include_bytes!("../assets/earth_height.png");

// ---------- Minimal right-handed column-major Mat4 math (wgpu NDC z in [0, 1]) ----------

#[inline]
fn v_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn v_dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn v_cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn v_norm(v: [f32; 3]) -> [f32; 3] {
    let l = v_dot(v, v).sqrt();
    if l < 1e-6 { [0.0, 1.0, 0.0] } else { [v[0] / l, v[1] / l, v[2] / l] }
}

pub fn mat4_mul(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0f32; 4]; 4];
    for c in 0..4 {
        for r in 0..4 {
            out[c][r] = a[0][r] * b[c][0]
                + a[1][r] * b[c][1]
                + a[2][r] * b[c][2]
                + a[3][r] * b[c][3];
        }
    }
    out
}

pub fn mat4_perspective_rh_zo(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> [[f32; 4]; 4] {
    let f = 1.0 / (fov_y_rad * 0.5).tan();
    let nf = 1.0 / (near - far);
    [
        [f / aspect.max(0.1), 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, far * nf, -1.0],
        [0.0, 0.0, near * far * nf, 0.0],
    ]
}

pub fn mat4_look_at_rh(eye: [f32; 3], target: [f32; 3], up: [f32; 3]) -> [[f32; 4]; 4] {
    let f = v_norm(v_sub(target, eye));
    let s = v_norm(v_cross(f, up));
    let u = v_cross(s, f);
    [
        [s[0], u[0], -f[0], 0.0],
        [s[1], u[1], -f[1], 0.0],
        [s[2], u[2], -f[2], 0.0],
        [-v_dot(s, eye), -v_dot(u, eye), v_dot(f, eye), 1.0],
    ]
}

pub fn orbital_camera_eye(cam_lat_deg: f64, cam_lng_deg: f64, dist: f32) -> [f32; 3] {
    let clamped_lat = cam_lat_deg.clamp(-80.0, 80.0);
    let n = mesh_gen::lat_lng_to_unit_vec(clamped_lat, cam_lng_deg);
    [n[0] * dist, n[1] * dist, n[2] * dist]
}

pub fn diorama_camera_eye(yaw: f32, pitch: f32, dist: f32) -> [f32; 3] {
    let p = pitch.clamp(0.24, 1.24);
    let d = dist.clamp(4.6, 19.5);
    [
        d * p.cos() * yaw.sin(),
        0.25 + d * p.sin(),
        d * p.cos() * yaw.cos(),
    ]
}

/// Computes world-space camera ray `(origin, dir)` for a click `(x, y)` inside `(w, h)`.
pub fn screen_ray(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    eye: [f32; 3],
    target: [f32; 3],
    fov_y_rad: f32,
) -> ([f32; 3], [f32; 3]) {
    let aspect = (w / h.max(1.0)).max(0.1);
    let ndc_x = (x / w.max(1.0)) * 2.0 - 1.0;
    let ndc_y = 1.0 - (y / h.max(1.0)) * 2.0;

    let forward = v_norm(v_sub(target, eye));
    let right = v_norm(v_cross(forward, [0.0, 1.0, 0.0]));
    let up = v_cross(right, forward);

    let tan_half = (fov_y_rad * 0.5).tan();
    let dir = v_norm([
        forward[0] + right[0] * ndc_x * aspect * tan_half + up[0] * ndc_y * tan_half,
        forward[1] + right[1] * ndc_x * aspect * tan_half + up[1] * ndc_y * tan_half,
        forward[2] + right[2] * ndc_x * aspect * tan_half + up[2] * ndc_y * tan_half,
    ]);
    (eye, dir)
}

/// Exact ray-sphere pick on the orbital Earth returning WGS84 `(lat_deg, lng_deg)`.
pub fn screen_point_to_lat_lng(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    cam_lat_deg: f64,
    cam_lng_deg: f64,
    zoom: f32,
) -> Option<(f64, f64)> {
    if w <= 1.0 || h <= 1.0 {
        return None;
    }
    let eye = orbital_camera_eye(cam_lat_deg, cam_lng_deg, zoom.clamp(1.56, 3.60));
    let (ro, rd) = screen_ray(x, y, w, h, eye, [0.0, 0.0, 0.0], 0.72);
    let b = v_dot(ro, rd);
    let c = v_dot(ro, ro) - 1.0;
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    let t = -b - disc.sqrt();
    if t <= 0.0 {
        return None;
    }
    let hit = v_norm([ro[0] + rd[0] * t, ro[1] + rd[1] * t, ro[2] + rd[2] * t]);
    let lat_deg = (hit[1].clamp(-1.0, 1.0).asin() * (180.0 / PI)) as f64;
    let lng_deg = ((-hit[2]).atan2(hit[0]) * (180.0 / PI)) as f64;
    Some((lat_deg, lng_deg))
}

/// Exact ray-plane pick on the 37-hex local diorama returning the clicked hex index.
pub fn screen_point_to_hex(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    yaw: f32,
    pitch: f32,
    dist: f32,
    hexes: &[DioramaHexMeta],
) -> Option<usize> {
    if w <= 1.0 || h <= 1.0 {
        return None;
    }
    let eye = diorama_camera_eye(yaw, pitch, dist);
    let (ro, rd) = screen_ray(x, y, w, h, eye, [0.0, 0.25, 0.0], 0.70);
    mesh_gen::pick_diorama_hex(ro, rd, hexes)
}

// ---------- GPU Uniform Layouts ----------

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FrameUniforms {
    view_proj: [[f32; 4]; 4],
    eye_time: [f32; 4],        // [eye_x, eye_y, eye_z, time_sec]
    sun_stress: [f32; 4],      // [sun_x, sun_y, sun_z, stress_0_to_1]
    sel_hex: [f32; 4],         // [hex_cx, hex_cz, hex_radius, mode (0=orbital, 1=diorama)]
    atmo_fog: [f32; 4],        // [fog_r, fog_g, fog_b, fog_density]
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BlitUniforms {
    rect: [f32; 4],
    viewport_flags: [f32; 4],  // [vp_w, vp_h, encoded_srgb, 0]
}

// ---------- WGSL Shaders ----------

const BACKDROP_WGSL: &str = r#"
struct FrameUniforms {
    view_proj: mat4x4<f32>,
    eye_time: vec4<f32>,
    sun_stress: vec4<f32>,
    sel_hex: vec4<f32>,
    atmo_fog: vec4<f32>,
}
@group(0) @binding(0) var<uniform> u: FrameUniforms;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) idx: u32) -> VsOut {
    let corner = vec2<f32>(f32(idx & 1u), f32(idx >> 1u));
    return VsOut(vec4<f32>(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.9999, 1.0), corner);
}

fn hash21(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(123.34, 456.21));
    return fract((q.x + q.y + dot(q, q + 45.32)) * 13.7);
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    let stress = clamp(u.sun_stress.w, 0.0, 1.0);
    let time = u.eye_time.w;
    let is_diorama = u.sel_hex.w > 0.5;

    if is_diorama {
        // Editorial sunlit sky dome (Harmony: airy mist morning -> Surge: amber afternoon -> Redline: smoky twilight)
        let sky_top_h = vec3<f32>(0.22, 0.49, 0.62);
        let sky_hor_h = vec3<f32>(0.78, 0.89, 0.87);
        let sky_top_r = vec3<f32>(0.32, 0.14, 0.12);
        let sky_hor_r = vec3<f32>(0.78, 0.44, 0.25);
        let top = mix(sky_top_h, sky_top_r, stress);
        let hor = mix(sky_hor_h, sky_hor_r, stress);
        let t = smoothstep(0.0, 0.96, 1.0 - in.uv.y);
        var col = mix(hor, top, t);
        // Soft sunlit disc glow in upper-left sky
        let sd = length(in.uv - vec2<f32>(0.20, 0.20));
        col = col + mix(vec3<f32>(1.0, 0.96, 0.82), vec3<f32>(1.0, 0.58, 0.26), stress) * exp(-sd * 6.5) * 0.28;
        // Whisper-soft horizontal editorial cloud bands high in the sky
        let cy = in.uv.y;
        let band1 = exp(-pow((cy - 0.18) * 14.0, 2.0)) * (0.5 + 0.5 * sin(in.uv.x * 7.0 + time * 0.05));
        let band2 = exp(-pow((cy - 0.29) * 18.0, 2.0)) * (0.5 + 0.5 * sin(in.uv.x * 11.0 - time * 0.04 + 2.0));
        let wisp_col = mix(vec3<f32>(0.96, 0.98, 0.97), vec3<f32>(0.96, 0.72, 0.54), stress);
        col = mix(col, wisp_col, clamp((band1 * 0.16 + band2 * 0.11), 0.0, 0.22));
        return vec4<f32>(col, 1.0);
    }

    // Orbital deep editorial atlas space + subtle atmosphere glow behind Earth
    let d = length(in.uv - vec2<f32>(0.5, 0.5));
    let bg_a = vec3<f32>(0.025, 0.055, 0.072);
    let bg_b = vec3<f32>(0.052, 0.105, 0.128);
    let bg_stress = vec3<f32>(0.13, 0.052, 0.036);
    var col = mix(mix(bg_b, bg_stress, stress * 0.65), bg_a, smoothstep(0.18, 0.72, d));

    let halo_col = mix(vec3<f32>(0.28, 0.78, 0.72), vec3<f32>(0.96, 0.34, 0.16), stress);
    col = col + halo_col * exp(-max(0.0, d - 0.24) * 9.0) * (0.22 + stress * 0.18);

    // Pinpoint crisp starfield
    let sc = in.uv * vec2<f32>(120.0, 74.0);
    let cell = floor(sc);
    let rnd = hash21(cell);
    if rnd > 0.986 {
        let local = fract(sc) - vec2<f32>(0.5, 0.5);
        let tw = 0.6 + 0.4 * sin(time * 2.1 + rnd * 50.0);
        let star = smoothstep(0.18, 0.02, length(local)) * tw * 0.75;
        col = col + vec3<f32>(0.84, 0.94, 0.94) * star;
    }
    return vec4<f32>(col, 1.0);
}
"#;

const GLOBE_MESH_WGSL: &str = r#"
struct FrameUniforms {
    view_proj: mat4x4<f32>,
    eye_time: vec4<f32>,
    sun_stress: vec4<f32>,
    sel_hex: vec4<f32>,
    atmo_fog: vec4<f32>,
}
@group(0) @binding(0) var<uniform> u: FrameUniforms;
@group(0) @binding(1) var atlas_tex: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
}
struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
}

@vertex
fn vs(in: VsIn) -> VsOut {
    return VsOut(u.view_proj * vec4<f32>(in.pos, 1.0), in.pos, normalize(in.normal), in.uv);
}

fn hash2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(0.1031, 0.1030));
    let r = q + dot(q, q + 33.33);
    return fract((r.x + r.y) * r.x);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2<f32>(1.0, 0.0));
    let c = hash2(i + vec2<f32>(0.0, 1.0));
    let d = hash2(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, s.x), mix(c, d, s.x), s.y);
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let eye_dir = normalize(u.eye_time.xyz - in.world_pos);
    let sun_dir = normalize(u.sun_stress.xyz);
    let stress = clamp(u.sun_stress.w, 0.0, 1.0);
    let time = u.eye_time.w;

    var albedo = textureSample(atlas_tex, atlas_sampler, in.uv).rgb;

    // Subtle crisp cartographic 15-degree graticule
    let lat_deg = abs(in.uv.y - 0.5) * 180.0;
    let lng_deg = in.uv.x * 360.0;
    let glat = abs(fract(lat_deg / 15.0) - 0.5);
    let glng = abs(fract(lng_deg / 15.0) - 0.5);
    let grid = smoothstep(0.490, 0.5, max(glat, glng));
    albedo = mix(albedo, vec3<f32>(0.76, 0.88, 0.86), grid * 0.14);

    // Reality Tether subtle warm drought shift during Surge/Redline
    let is_ocean = albedo.b > albedo.g + 0.05;
    if !is_ocean {
        albedo = mix(albedo, vec3<f32>(0.68, 0.44, 0.24), stress * 0.28);
    }

    // Soft sunlit terminator + warm ambient bounce (dark side stays legible like an editorial globe!)
    let ndl = max(dot(n, sun_dir), 0.0);
    let hemi = 0.5 + 0.5 * n.y;
    let ambient = mix(vec3<f32>(0.34, 0.38, 0.44), vec3<f32>(0.46, 0.48, 0.46), hemi);
    var lit = albedo * (ambient + vec3<f32>(0.96, 0.94, 0.86) * ndl * 0.82);

    // Ocean specular glint
    if is_ocean {
        let half_v = normalize(sun_dir + eye_dir);
        let spec = pow(max(dot(n, half_v), 0.0), 40.0) * 0.26 * ndl;
        lit = lit + vec3<f32>(0.85, 0.95, 0.98) * spec;
    }

    // Whisper-light drifting cloud bands (keeps crisp coastlines & rivers clearly legible!)
    let cuv = vec2<f32>(in.uv.x * 16.0 + time * 0.008, in.uv.y * 8.0);
    let clouds = smoothstep(0.66, 0.88, vnoise(cuv) * 0.65 + vnoise(cuv * 2.3 + 4.1) * 0.35);
    let cloud_col = mix(vec3<f32>(0.95, 0.97, 0.98), vec3<f32>(0.96, 0.72, 0.56), stress * 0.55);
    lit = mix(lit, cloud_col * (0.45 + 0.55 * ndl), clouds * 0.22);

    // Fresnel atmospheric rim tied directly to Reality Tether status
    let fresnel = pow(1.0 - max(dot(n, eye_dir), 0.0), 3.1);
    let rim_col = mix(vec3<f32>(0.38, 0.86, 0.80), vec3<f32>(0.96, 0.32, 0.16), stress);
    lit = lit + rim_col * fresnel * (0.48 + stress * 0.35);

    return vec4<f32>(clamp(lit, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

const SCENE_3D_WGSL: &str = r#"
struct FrameUniforms {
    view_proj: mat4x4<f32>,
    eye_time: vec4<f32>,
    sun_stress: vec4<f32>,
    sel_hex: vec4<f32>,
    atmo_fog: vec4<f32>,
}
@group(0) @binding(0) var<uniform> u: FrameUniforms;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) anim_kind: f32,
}
struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) anim_kind: f32,
}

@vertex
fn vs(in: VsIn) -> VsOut {
    let t = u.eye_time.w;
    var p = in.pos;
    // Gentle breeze sway on foliage crowns
    if abs(in.anim_kind - 1.0) < 0.25 {
        let sway = sin(t * 1.9 + p.x * 2.4 + p.z * 1.7) * 0.016;
        p.x = p.x + sway;
        p.z = p.z + sway * 0.6;
    } else if abs(in.anim_kind - 2.0) < 0.25 {
        // Flickering wildfire flames
        let flick = sin(t * 8.5 + p.x * 9.0 + p.z * 7.0) * 0.025;
        p.y = p.y + abs(flick);
    }
    return VsOut(u.view_proj * vec4<f32>(p, 1.0), p, normalize(in.normal), in.color, in.anim_kind);
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let sun_dir = normalize(u.sun_stress.xyz);
    let eye_dir = normalize(u.eye_time.xyz - in.world_pos);
    let time = u.eye_time.w;
    let is_diorama = u.sel_hex.w > 0.5;

    // Self-lit emissive flames & pulsing beacon rings
    if abs(in.anim_kind - 2.0) < 0.25 {
        let pulse = 0.88 + 0.22 * sin(time * 9.0 + in.world_pos.x * 5.0);
        return vec4<f32>(clamp(in.color * pulse * 1.15, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
    }
    if abs(in.anim_kind - 3.0) < 0.25 {
        let pulse = 0.82 + 0.18 * sin(time * 3.0);
        return vec4<f32>(clamp(in.color * pulse * 1.1, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
    }

    // Crisp Monument Valley / Dorfromantik directional sun + cool sky / warm soil hemisphere bounce
    let ndl = max(dot(n, sun_dir), 0.0);
    let hemi = 0.5 + 0.5 * n.y;
    let sky_bounce = mix(vec3<f32>(0.34, 0.30, 0.26), vec3<f32>(0.50, 0.62, 0.66), hemi);
    let sun_col = mix(vec3<f32>(1.0, 0.94, 0.80), vec3<f32>(1.0, 0.62, 0.36), u.sun_stress.w);
    var lit = in.color * (sky_bounce + sun_col * ndl * 0.82);

    // Subtle specular shimmer on delta rivers & coastal water caps
    if abs(in.anim_kind - 4.0) < 0.25 {
        let ripple = sin(in.world_pos.x * 5.5 + time * 1.8) * cos(in.world_pos.z * 4.8 - time * 1.3);
        lit = lit + vec3<f32>(0.06, 0.12, 0.13) * (0.5 + 0.5 * ripple);
        let hv = normalize(sun_dir + eye_dir);
        let sp = pow(max(dot(n, hv), 0.0), 32.0) * 0.30 * ndl;
        lit = lit + vec3<f32>(0.90, 0.96, 0.95) * sp;
    }

    // Crisp golden-ivory highlight border on the selected hex inside diorama mode
    if is_diorama && u.sel_hex.z > 0.1 {
        let dx = in.world_pos.x - u.sel_hex.x;
        let dz = in.world_pos.z - u.sel_hex.y;
        let dist = sqrt(dx * dx + dz * dz);
        if in.normal.y > 0.75 && dist > u.sel_hex.z * 0.76 && dist < u.sel_hex.z * 1.01 {
            lit = mix(lit, vec3<f32>(1.0, 0.94, 0.58), 0.65);
        }
    }

    // Gentle aerial perspective distance fog (only softening the far island rim in diorama close-up)
    if is_diorama {
        let cam_dist = length(u.eye_time.xyz - in.world_pos);
        let fog_t = smoothstep(18.0, 35.0, cam_dist) * u.atmo_fog.w;
        lit = mix(lit, u.atmo_fog.xyz, fog_t);
    }

    return vec4<f32>(clamp(lit, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

const BLIT_WGSL: &str = r#"
struct BlitUniforms {
    rect: vec4<f32>,
    viewport_flags: vec4<f32>,
}
@group(0) @binding(0) var<uniform> b: BlitUniforms;
@group(0) @binding(1) var color_tex: texture_2d<f32>;
@group(0) @binding(2) var color_samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) idx: u32) -> VsOut {
    let corner = vec2<f32>(f32(idx & 1u), f32(idx >> 1u));
    let px = b.rect.xy + corner * b.rect.zw;
    let ndc = (px / max(b.viewport_flags.xy, vec2<f32>(1.0, 1.0))) * 2.0 - 1.0;
    return VsOut(vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0), corner);
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    let c = textureSample(color_tex, color_samp, in.uv).rgb;
    let out_c = select(pow(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(2.2)), c, b.viewport_flags.z > 0.5);
    return vec4<f32>(out_c, 1.0);
}
"#;

// ---------- GPU Engine ----------

struct OffscreenTarget {
    width: u32,
    height: u32,
    color_view: rune_gpu::TextureView,
    depth_view: rune_gpu::TextureView,
    blit_bg: rune_gpu::BindGroup,
}

struct GlobeEngine {
    frame_buf: rune_gpu::Buffer,
    frame_bg: rune_gpu::BindGroup,
    globe_bg: rune_gpu::BindGroup,
    blit_buf: rune_gpu::Buffer,
    blit_bgl: rune_gpu::BindGroupLayout,
    blit_sampler: rune_gpu::Sampler,

    backdrop_pipe: rune_gpu::RenderPipeline,
    globe_pipe: rune_gpu::RenderPipeline,
    scene_pipe: rune_gpu::RenderPipeline,
    blit_shader: rune_gpu::ShaderModule,
    blit_pipes: HashMap<rune_gpu::TextureFormat, rune_gpu::RenderPipeline>,

    sphere_vb: rune_gpu::Buffer,
    sphere_ib: rune_gpu::Buffer,
    sphere_index_count: u32,

    marker_vb: rune_gpu::Buffer,
    marker_vert_count: u32,
    marker_key: u64,

    diorama_vb: rune_gpu::Buffer,
    diorama_vert_count: u32,
    diorama_key: u64,

    target: Option<OffscreenTarget>,
}

fn create_buffer_init<T: Pod>(
    device: &rune_gpu::Device,
    queue: &rune_gpu::Queue,
    label: &str,
    data: &[T],
    usage: rune_gpu::BufferUsages,
) -> rune_gpu::Buffer {
    let bytes = bytemuck::cast_slice(data);
    let size = (bytes.len() as u64).max(64);
    let buf = device.create_buffer(&rune_gpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: usage | rune_gpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    if !bytes.is_empty() {
        queue.write_buffer(&buf, 0, bytes);
    }
    buf
}

fn create_or_upload_vb(
    device: &rune_gpu::Device,
    queue: &rune_gpu::Queue,
    existing: &mut rune_gpu::Buffer,
    label: &str,
    data: &[SceneVertex],
) -> u32 {
    let bytes = bytemuck::cast_slice(data);
    let needed = (bytes.len() as u64).max(64);
    if existing.size() < needed {
        *existing = device.create_buffer(&rune_gpu::BufferDescriptor {
            label: Some(label),
            size: needed.next_power_of_two(),
            usage: rune_gpu::BufferUsages::VERTEX | rune_gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
    }
    if !bytes.is_empty() {
        queue.write_buffer(existing, 0, bytes);
    }
    data.len() as u32
}

impl GlobeEngine {
    fn new(device: &rune_gpu::Device, queue: &rune_gpu::Queue) -> Self {
        rune::gpu::register_wgsl_compiler();

        // Decode embedded real Natural Earth 50m + Terrarium z=3 atlas & heightmap!
        let atlas_png = rune_codecs::png::decode_rgba8(EARTH_ATLAS_PNG, DecodeLimits::default())
            .expect("decode embedded earth_atlas.png");
        let height_png = rune_codecs::png::decode_rgba8(EARTH_HEIGHT_PNG, DecodeLimits::default())
            .expect("decode embedded earth_height.png");

        let atlas_tex = device.create_texture(&rune_gpu::TextureDescriptor {
            label: Some("earth-atlas-tex"),
            size: rune_gpu::Extent3d {
                width: atlas_png.info.width,
                height: atlas_png.info.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: rune_gpu::TextureDimension::D2,
            format: rune_gpu::TextureFormat::Rgba8Unorm,
            usage: rune_gpu::TextureUsages::TEXTURE_BINDING | rune_gpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            rune_gpu::TexelCopyTextureInfo {
                texture: &atlas_tex,
                mip_level: 0,
                origin: rune_gpu::Origin3d::ZERO,
                aspect: rune_gpu::TextureAspect::All,
            },
            &atlas_png.pixels,
            rune_gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(atlas_png.info.width * 4),
                rows_per_image: Some(atlas_png.info.height),
            },
            rune_gpu::Extent3d {
                width: atlas_png.info.width,
                height: atlas_png.info.height,
                depth_or_array_layers: 1,
            },
        );
        let atlas_view = atlas_tex.create_view(&Default::default());
        let atlas_sampler = device.create_sampler(&rune_gpu::SamplerDescriptor {
            address_mode_u: rune_gpu::AddressMode::Repeat,
            address_mode_v: rune_gpu::AddressMode::ClampToEdge,
            mag_filter: rune_gpu::FilterMode::Linear,
            min_filter: rune_gpu::FilterMode::Linear,
            ..Default::default()
        });

        let (sphere_verts, sphere_idx) = mesh_gen::build_earth_sphere_mesh(
            &height_png.pixels,
            height_png.info.width as usize,
            height_png.info.height as usize,
        );
        let sphere_vb = create_buffer_init(device, queue, "earth-sphere-vb", &sphere_verts, rune_gpu::BufferUsages::VERTEX);
        let sphere_ib = create_buffer_init(device, queue, "earth-sphere-ib", &sphere_idx, rune_gpu::BufferUsages::INDEX);

        let frame_buf = device.create_buffer(&rune_gpu::BufferDescriptor {
            label: Some("frame-uniforms"),
            size: std::mem::size_of::<FrameUniforms>() as u64,
            usage: rune_gpu::BufferUsages::UNIFORM | rune_gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let frame_bgl = device.create_bind_group_layout(&rune_gpu::BindGroupLayoutDescriptor {
            label: Some("frame-bgl"),
            entries: &[rune_gpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: rune_gpu::ShaderStages::VERTEX_FRAGMENT,
                ty: rune_gpu::BindingType::Buffer {
                    ty: rune_gpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let frame_bg = device.create_bind_group(&rune_gpu::BindGroupDescriptor {
            label: Some("frame-bg"),
            layout: &frame_bgl,
            entries: &[rune_gpu::BindGroupEntry {
                binding: 0,
                resource: frame_buf.as_entire_binding(),
            }],
        });

        let globe_bgl = device.create_bind_group_layout(&rune_gpu::BindGroupLayoutDescriptor {
            label: Some("globe-bgl"),
            entries: &[
                rune_gpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: rune_gpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: rune_gpu::BindingType::Buffer {
                        ty: rune_gpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                rune_gpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: rune_gpu::ShaderStages::FRAGMENT,
                    ty: rune_gpu::BindingType::Texture {
                        sample_type: rune_gpu::TextureSampleType::Float { filterable: true },
                        view_dimension: rune_gpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                rune_gpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: rune_gpu::ShaderStages::FRAGMENT,
                    ty: rune_gpu::BindingType::Sampler(rune_gpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let globe_bg = device.create_bind_group(&rune_gpu::BindGroupDescriptor {
            label: Some("globe-bg"),
            layout: &globe_bgl,
            entries: &[
                rune_gpu::BindGroupEntry { binding: 0, resource: frame_buf.as_entire_binding() },
                rune_gpu::BindGroupEntry { binding: 1, resource: rune_gpu::BindingResource::TextureView(&atlas_view) },
                rune_gpu::BindGroupEntry { binding: 2, resource: rune_gpu::BindingResource::Sampler(&atlas_sampler) },
            ],
        });

        let blit_buf = device.create_buffer(&rune_gpu::BufferDescriptor {
            label: Some("blit-uniforms"),
            size: std::mem::size_of::<BlitUniforms>() as u64,
            usage: rune_gpu::BufferUsages::UNIFORM | rune_gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let blit_bgl = device.create_bind_group_layout(&rune_gpu::BindGroupLayoutDescriptor {
            label: Some("blit-bgl"),
            entries: &[
                rune_gpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: rune_gpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: rune_gpu::BindingType::Buffer {
                        ty: rune_gpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                rune_gpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: rune_gpu::ShaderStages::FRAGMENT,
                    ty: rune_gpu::BindingType::Texture {
                        sample_type: rune_gpu::TextureSampleType::Float { filterable: true },
                        view_dimension: rune_gpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                rune_gpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: rune_gpu::ShaderStages::FRAGMENT,
                    ty: rune_gpu::BindingType::Sampler(rune_gpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let blit_sampler = device.create_sampler(&rune_gpu::SamplerDescriptor {
            mag_filter: rune_gpu::FilterMode::Linear,
            min_filter: rune_gpu::FilterMode::Linear,
            ..Default::default()
        });

        let color_fmt = rune_gpu::TextureFormat::Rgba8Unorm;
        let depth_state = Some(rune_gpu::DepthStencilState {
            format: rune_gpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(rune_gpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: Default::default(),
        });

        let backdrop_mod = device.create_shader_module(rune_gpu::ShaderModuleDescriptor {
            label: Some("backdrop-wgsl"),
            source: rune_gpu::ShaderSource::Wgsl(BACKDROP_WGSL.into()),
        });
        let backdrop_layout = device.create_pipeline_layout(&rune_gpu::PipelineLayoutDescriptor {
            label: Some("backdrop-layout"),
            bind_group_layouts: &[Some(&frame_bgl)],
            immediate_size: 0,
        });
        let backdrop_pipe = device.create_render_pipeline(&rune_gpu::RenderPipelineDescriptor {
            label: Some("backdrop-pipe"),
            layout: Some(&backdrop_layout),
            vertex: rune_gpu::VertexState { module: &backdrop_mod, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(rune_gpu::FragmentState { module: &backdrop_mod, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(color_fmt.into())] }),
            primitive: rune_gpu::PrimitiveState { topology: rune_gpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: Some(rune_gpu::DepthStencilState {
                format: rune_gpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(rune_gpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        let globe_mod = device.create_shader_module(rune_gpu::ShaderModuleDescriptor {
            label: Some("globe-mesh-wgsl"),
            source: rune_gpu::ShaderSource::Wgsl(GLOBE_MESH_WGSL.into()),
        });
        let globe_layout = device.create_pipeline_layout(&rune_gpu::PipelineLayoutDescriptor {
            label: Some("globe-layout"),
            bind_group_layouts: &[Some(&globe_bgl)],
            immediate_size: 0,
        });
        let globe_vb_layout = [Some(rune_gpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GlobeVertex>() as u64,
            step_mode: rune_gpu::VertexStepMode::Vertex,
            attributes: &[
                rune_gpu::VertexAttribute { format: rune_gpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                rune_gpu::VertexAttribute { format: rune_gpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                rune_gpu::VertexAttribute { format: rune_gpu::VertexFormat::Float32x2, offset: 24, shader_location: 2 },
            ],
        })];
        let globe_pipe = device.create_render_pipeline(&rune_gpu::RenderPipelineDescriptor {
            label: Some("globe-mesh-pipe"),
            layout: Some(&globe_layout),
            vertex: rune_gpu::VertexState { module: &globe_mod, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &globe_vb_layout },
            fragment: Some(rune_gpu::FragmentState { module: &globe_mod, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(color_fmt.into())] }),
            primitive: rune_gpu::PrimitiveState {
                topology: rune_gpu::PrimitiveTopology::TriangleList,
                front_face: rune_gpu::FrontFace::Ccw,
                cull_mode: Some(rune_gpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: depth_state.clone(),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        let scene_mod = device.create_shader_module(rune_gpu::ShaderModuleDescriptor {
            label: Some("scene-3d-wgsl"),
            source: rune_gpu::ShaderSource::Wgsl(SCENE_3D_WGSL.into()),
        });
        let scene_layout = device.create_pipeline_layout(&rune_gpu::PipelineLayoutDescriptor {
            label: Some("scene-layout"),
            bind_group_layouts: &[Some(&frame_bgl)],
            immediate_size: 0,
        });
        let scene_vb_layout = [Some(rune_gpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SceneVertex>() as u64,
            step_mode: rune_gpu::VertexStepMode::Vertex,
            attributes: &[
                rune_gpu::VertexAttribute { format: rune_gpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                rune_gpu::VertexAttribute { format: rune_gpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                rune_gpu::VertexAttribute { format: rune_gpu::VertexFormat::Float32x3, offset: 24, shader_location: 2 },
                rune_gpu::VertexAttribute { format: rune_gpu::VertexFormat::Float32, offset: 36, shader_location: 3 },
            ],
        })];
        let scene_pipe = device.create_render_pipeline(&rune_gpu::RenderPipelineDescriptor {
            label: Some("scene-3d-pipe"),
            layout: Some(&scene_layout),
            vertex: rune_gpu::VertexState { module: &scene_mod, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &scene_vb_layout },
            fragment: Some(rune_gpu::FragmentState { module: &scene_mod, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(color_fmt.into())] }),
            primitive: rune_gpu::PrimitiveState {
                topology: rune_gpu::PrimitiveTopology::TriangleList,
                front_face: rune_gpu::FrontFace::Ccw,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: depth_state,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        let blit_shader = device.create_shader_module(rune_gpu::ShaderModuleDescriptor {
            label: Some("blit-wgsl"),
            source: rune_gpu::ShaderSource::Wgsl(BLIT_WGSL.into()),
        });

        let marker_vb = device.create_buffer(&rune_gpu::BufferDescriptor {
            label: Some("marker-vb"),
            size: 64 * 1024,
            usage: rune_gpu::BufferUsages::VERTEX | rune_gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let diorama_vb = device.create_buffer(&rune_gpu::BufferDescriptor {
            label: Some("diorama-vb"),
            size: 1024 * 1024,
            usage: rune_gpu::BufferUsages::VERTEX | rune_gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            frame_buf,
            frame_bg,
            globe_bg,
            blit_buf,
            blit_bgl,
            blit_sampler,
            backdrop_pipe,
            globe_pipe,
            scene_pipe,
            blit_shader,
            blit_pipes: HashMap::new(),
            sphere_vb,
            sphere_ib,
            sphere_index_count: sphere_idx.len() as u32,
            marker_vb,
            marker_vert_count: 0,
            marker_key: u64::MAX,
            diorama_vb,
            diorama_vert_count: 0,
            diorama_key: u64::MAX,
            target: None,
        }
    }

    fn ensure_offscreen(&mut self, device: &rune_gpu::Device, w: u32, h: u32) {
        let w = w.max(64).min(4096);
        let h = h.max(64).min(4096);
        if self.target.as_ref().is_some_and(|t| t.width == w && t.height == h) {
            return;
        }
        let color_tex = device.create_texture(&rune_gpu::TextureDescriptor {
            label: Some("3d-color-target"),
            size: rune_gpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: rune_gpu::TextureDimension::D2,
            format: rune_gpu::TextureFormat::Rgba8Unorm,
            usage: rune_gpu::TextureUsages::RENDER_ATTACHMENT | rune_gpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let depth_tex = device.create_texture(&rune_gpu::TextureDescriptor {
            label: Some("3d-depth-target"),
            size: rune_gpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: rune_gpu::TextureDimension::D2,
            format: rune_gpu::TextureFormat::Depth32Float,
            usage: rune_gpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let color_view = color_tex.create_view(&Default::default());
        let depth_view = depth_tex.create_view(&Default::default());
        let blit_bg = device.create_bind_group(&rune_gpu::BindGroupDescriptor {
            label: Some("blit-bg"),
            layout: &self.blit_bgl,
            entries: &[
                rune_gpu::BindGroupEntry { binding: 0, resource: self.blit_buf.as_entire_binding() },
                rune_gpu::BindGroupEntry { binding: 1, resource: rune_gpu::BindingResource::TextureView(&color_view) },
                rune_gpu::BindGroupEntry { binding: 2, resource: rune_gpu::BindingResource::Sampler(&self.blit_sampler) },
            ],
        });
        self.target = Some(OffscreenTarget { width: w, height: h, color_view, depth_view, blit_bg });
    }

    fn blit_pipeline_for(&mut self, device: &rune_gpu::Device, fmt: rune_gpu::TextureFormat) -> &rune_gpu::RenderPipeline {
        let shader = &self.blit_shader;
        let bgl = &self.blit_bgl;
        self.blit_pipes.entry(fmt).or_insert_with(|| {
            let layout = device.create_pipeline_layout(&rune_gpu::PipelineLayoutDescriptor {
                label: Some("blit-layout"),
                bind_group_layouts: &[Some(bgl)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&rune_gpu::RenderPipelineDescriptor {
                label: Some("blit-pipe"),
                layout: Some(&layout),
                vertex: rune_gpu::VertexState { module: shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                fragment: Some(rune_gpu::FragmentState { module: shader, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(fmt.into())] }),
                primitive: rune_gpu::PrimitiveState { topology: rune_gpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        })
    }
}

#[derive(Default)]
pub struct GlobeCompositor {
    key: Option<DeviceKey>,
    engine: Option<GlobeEngine>,
    time: f32,
}

impl GlobeCompositor {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Compositor<crate::AppState> for GlobeCompositor {
    fn render(&mut self, f: &mut Frame<'_, crate::AppState>) {
        if self.key != Some(f.device_key()) {
            self.key = Some(f.device_key());
            self.engine = Some(GlobeEngine::new(f.device, f.queue));
        }
        let Some(engine) = self.engine.as_mut() else {
            return f.draw_ui();
        };

        self.time += f.dt as f32;

        // Read viewport size from Rune's laid-out slot
        let slot_rect = f
            .rt
            .presented("globe-canvas")
            .map(|r| r.0)
            .unwrap_or([0.0, 0.0, f.size.0 as f32, f.size.1 as f32]);
        let rt_w = (slot_rect[2].round() as u32).max(256);
        let rt_h = (slot_rect[3].round() as u32).max(256);
        engine.ensure_offscreen(f.device, rt_w, rt_h);

        let state = &f.rt.state;
        let is_diorama = state.is_diorama_mode();
        let aspect = (rt_w as f32) / (rt_h as f32).max(1.0);
        let overshoot = state.snapshot.reality_result.overshoot_ratio as f32;
        let stress = (overshoot / 1.25).clamp(0.0, 1.0);

        let (view_proj, eye, sun_dir, sel_hex, atmo_fog) = if is_diorama {
            let eye = diorama_camera_eye(state.diorama_yaw, state.diorama_pitch, state.diorama_dist);
            let vp = mat4_mul(
                mat4_perspective_rh_zo(0.70, aspect, 0.2, 60.0),
                mat4_look_at_rh(eye, [0.0, 0.25, 0.0], [0.0, 1.0, 0.0]),
            );
            let sel = state
                .diorama
                .hexes
                .get(state.selected_hex_idx)
                .map(|h| [h.center_x, h.center_z, mesh_gen::HEX_OUTER_RADIUS, 1.0])
                .unwrap_or([0.0, 0.0, 0.0, 1.0]);
            let fog_r = 0.72 + stress * 0.08;
            let fog_g = 0.85 - stress * 0.42;
            let fog_b = 0.83 - stress * 0.56;
            (vp, eye, v_norm([0.65, 0.88, 0.52]), sel, [fog_r, fog_g, fog_b, 0.55])
        } else {
            let spin_offset = if state.auto_rotate && !rune::is_headless() {
                (self.time * 7.5) as f64
            } else {
                0.0
            };
            let cam_lng = state.cam_lng + spin_offset;
            let eye = orbital_camera_eye(state.cam_lat, cam_lng, state.zoom);
            let vp = mat4_mul(
                mat4_perspective_rh_zo(0.72, aspect, 0.08, 20.0),
                mat4_look_at_rh(eye, [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            );
            // Sun slightly offset from the camera to sculpt dramatic mountain relief across the globe
            let sun = v_norm([eye[0] * 0.7 - eye[2] * 0.55, 0.55, eye[2] * 0.7 + eye[0] * 0.55]);
            (vp, eye, sun, [0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0])
        };

        let frame_u = FrameUniforms {
            view_proj,
            eye_time: [eye[0], eye[1], eye[2], self.time],
            sun_stress: [sun_dir[0], sun_dir[1], sun_dir[2], stress],
            sel_hex,
            atmo_fog,
        };
        f.queue.write_buffer(&engine.frame_buf, 0, bytemuck::bytes_of(&frame_u));

        // Upload marker mesh when markers or selected location change
        let m_key = state.markers_version;
        if engine.marker_key != m_key {
            let verts = mesh_gen::build_globe_markers_mesh(
                &state.snapshot.markers,
                state.selected_lat,
                state.selected_lng,
            );
            engine.marker_vert_count =
                create_or_upload_vb(f.device, f.queue, &mut engine.marker_vb, "marker-vb", &verts);
            engine.marker_key = m_key;
        }

        // Upload 37-hex diorama mesh when location, DEM, or Reality Tether changes
        let d_key = state.diorama_version;
        if engine.diorama_key != d_key {
            engine.diorama_vert_count = create_or_upload_vb(
                f.device,
                f.queue,
                &mut engine.diorama_vb,
                "diorama-vb",
                &state.diorama.vertices,
            );
            engine.diorama_key = d_key;
        }

        // 1. Render real depth-buffered 3D scene into offscreen RGBA + Depth32Float targets
        if let Some(target) = engine.target.as_ref() {
            let mut pass = f.encoder.begin_render_pass(&rune_gpu::RenderPassDescriptor {
                label: Some("save-land-3d-pass"),
                color_attachments: &[Some(rune_gpu::RenderPassColorAttachment {
                    view: &target.color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: rune_gpu::Operations {
                        load: rune_gpu::LoadOp::Clear(rune_gpu::Color {
                            r: 0.03,
                            g: 0.06,
                            b: 0.08,
                            a: 1.0,
                        }),
                        store: rune_gpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(rune_gpu::RenderPassDepthStencilAttachment {
                    view: &target.depth_view,
                    depth_ops: Some(rune_gpu::Operations {
                        load: rune_gpu::LoadOp::Clear(1.0),
                        store: rune_gpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            // Always paint sky / deep orbital space backdrop first
            pass.set_pipeline(&engine.backdrop_pipe);
            pass.set_bind_group(0, &engine.frame_bg, &[]);
            pass.draw(0..4, 0..1);

            if is_diorama {
                if engine.diorama_vert_count > 0 {
                    pass.set_pipeline(&engine.scene_pipe);
                    pass.set_bind_group(0, &engine.frame_bg, &[]);
                    pass.set_vertex_buffer(0, engine.diorama_vb.slice(..));
                    pass.draw(0..engine.diorama_vert_count, 0..1);
                }
            } else {
                // Displaced Natural Earth 50m Globe
                pass.set_pipeline(&engine.globe_pipe);
                pass.set_bind_group(0, &engine.globe_bg, &[]);
                pass.set_vertex_buffer(0, engine.sphere_vb.slice(..));
                pass.set_index_buffer(engine.sphere_ib.slice(..), rune_gpu::IndexFormat::Uint32);
                pass.draw_indexed(0..engine.sphere_index_count, 0, 0..1);

                // 3D normal-aligned sanctuary pine beacons & wildfire flame cones
                if engine.marker_vert_count > 0 {
                    pass.set_pipeline(&engine.scene_pipe);
                    pass.set_bind_group(0, &engine.frame_bg, &[]);
                    pass.set_vertex_buffer(0, engine.marker_vb.slice(..));
                    pass.draw(0..engine.marker_vert_count, 0..1);
                }
            }
        }

        // 2. Blit our finished 3D frame cleanly into Rune's effect slot
        let (device, queue, clear) = (f.device, f.queue, f.rt.clear_color());
        f.prepare_ui();
        f.ui.draw_with(f.encoder, f.target, clear, &mut |pass, site| {
            if site.mark != GLOBE_SLOT {
                return;
            }
            let [x, y, w, h] = site.instance.rect;
            let blit_u = BlitUniforms {
                rect: [x - site.origin[0], y - site.origin[1], w, h],
                viewport_flags: [
                    site.size[0] as f32,
                    site.size[1] as f32,
                    if site.srgb_blend { 1.0 } else { 0.0 },
                    0.0,
                ],
            };
            queue.write_buffer(&engine.blit_buf, 0, bytemuck::bytes_of(&blit_u));
            engine.blit_pipeline_for(device, site.format);
            let Some(target) = engine.target.as_ref() else {
                return;
            };
            let Some(pipe) = engine.blit_pipes.get(&site.format) else {
                return;
            };
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, &target.blit_bg, &[]);
            pass.draw(0..4, 0..1);
        });
    }

    fn release_gpu(&mut self) {
        self.engine = None;
        self.key = None;
    }

    fn animating(&self) -> bool {
        !rune::is_headless()
    }
}
