//! Pure-Rust low-poly 3D mesh generator for Save Land 3D:
//!   - Displaced WGS84 Earth UV sphere (144x72) from real `earth_height.png`
//!   - 3D normal-aligned Sanctuary Hex Beacons & Wildfire Ember Plumes on the orbital globe
//!   - 37-Hex Real-Elevation Local Sanctuary Diorama with 7 distinct biome-authentic low-poly
//!     3D tree species, stilt mangroves, bamboo groves, cork oaks, umbrella acacias, alpine cedars,
//!     solar acoustic guard pods, biochar beds, wildlife corridor bridges, and wildfire fronts!

use std::f32::consts::PI;

use bytemuck::{Pod, Zeroable};

use crate::api::GlobeMarker;
use crate::terrain::LocalDemGrid;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct GlobeVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SceneVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
    /// `0.0` = static solid | `1.0` = tree canopy gentle wind sway | `2.0` = flickering flame |
    /// `3.0` = emissive pulsing beacon / smoke drift | `4.0` = shimmering water surface
    pub anim_kind: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HexKind {
    Water,
    ForestOwner,
    ForestNeighbor,
    UnclaimedMeadow,
    WildfireFront,
}

#[derive(Clone, Debug)]
pub struct DioramaHexMeta {
    pub q: i32,
    pub r: i32,
    pub center_x: f32,
    pub center_z: f32,
    pub top_y: f32,
    pub lat: f64,
    pub lng: f64,
    pub elev_m: i32,
    pub kind: HexKind,
    pub tier: u8,
}

pub struct DioramaMesh {
    pub vertices: Vec<SceneVertex>,
    pub hexes: Vec<DioramaHexMeta>,
    pub water_y: f32,
}

pub const HEX_OUTER_RADIUS: f32 = 0.90;
pub const HEX_STEP_SPACING: f32 = 0.99; // crisp narrow canyon gap showing strata/water

// ---------- Tiny vector math helpers (right-handed, +Y up) ----------

#[inline]
pub fn lat_lng_to_unit_vec(lat_deg: f64, lng_deg: f64) -> [f32; 3] {
    let lat = (lat_deg as f32) * (PI / 180.0);
    let lng = (lng_deg as f32) * (PI / 180.0);
    let cl = lat.cos();
    [cl * lng.cos(), lat.sin(), -cl * lng.sin()]
}

#[inline]
fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l < 1e-6 {
        [0.0, 1.0, 0.0]
    } else {
        [v[0] / l, v[1] / l, v[2] / l]
    }
}

#[inline]
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[inline]
fn hash_u(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    x = ((x >> ((x >> 28) + 4)) ^ x).wrapping_mul(277_803_737);
    x = (x >> 22) ^ x;
    (x as f32) / (u32::MAX as f32)
}

#[inline]
fn push_tri(out: &mut Vec<SceneVertex>, a: [f32; 3], b: [f32; 3], c: [f32; 3], col: [f32; 3], anim: f32) {
    let n = normalize(cross(sub(b, a), sub(c, a)));
    out.push(SceneVertex { pos: a, normal: n, color: col, anim_kind: anim });
    out.push(SceneVertex { pos: b, normal: n, color: col, anim_kind: anim });
    out.push(SceneVertex { pos: c, normal: n, color: col, anim_kind: anim });
}

#[inline]
fn push_quad(
    out: &mut Vec<SceneVertex>,
    a: [f32; 3],
    b: [f32; 3],
    c: [f32; 3],
    d: [f32; 3],
    col: [f32; 3],
    anim: f32,
) {
    push_tri(out, a, b, c, col, anim);
    push_tri(out, a, c, d, col, anim);
}

// ---------- 1. Displaced WGS84 Earth UV Sphere ----------

pub fn build_earth_sphere_mesh(
    height_rgba: &[u8],
    hw: usize,
    hh: usize,
) -> (Vec<GlobeVertex>, Vec<u32>) {
    let stacks = 72usize;
    let slices = 144usize;
    let mut verts = Vec::with_capacity((stacks + 1) * (slices + 1));
    let mut indices = Vec::with_capacity(stacks * slices * 6);

    let sample_h = |u: f32, v: f32| -> f32 {
        if hw == 0 || hh == 0 || height_rgba.len() < hw * hh * 4 {
            return 0.0;
        }
        let px = ((u.clamp(0.0, 1.0) * (hw - 1) as f32).round() as usize).min(hw - 1);
        let py = ((v.clamp(0.0, 1.0) * (hh - 1) as f32).round() as usize).min(hh - 1);
        let byte = height_rgba[(py * hw + px) * 4] as f32;
        // 128 = sea level; only extrude real land mountains subtly off the horizon!
        ((byte - 124.0) / 131.0).clamp(0.0, 1.0)
    };

    for st in 0..=stacks {
        let v = st as f32 / stacks as f32; // 0 = North Pole, 1 = South Pole
        let lat_rad = (0.5 - v) * PI;
        let cl = lat_rad.cos();
        let sl = lat_rad.sin();

        for slc in 0..=slices {
            let u = slc as f32 / slices as f32; // 0 = -180°W, 1 = +180°E
            let lng_rad = (u - 0.5) * 2.0 * PI;
            let n = [cl * lng_rad.cos(), sl, -cl * lng_rad.sin()];
            let elev = sample_h(u, v);
            let r = 1.0 + elev * 0.036;
            verts.push(GlobeVertex {
                pos: scale(n, r),
                normal: n,
                uv: [u, v],
            });
        }
    }

    let row_stride = slices + 1;
    for st in 0..stacks {
        for slc in 0..slices {
            let a = (st * row_stride + slc) as u32;
            let b = a + 1;
            let c = ((st + 1) * row_stride + slc) as u32;
            let d = c + 1;
            // CCW outward winding for (+Y up, +Z facing Americas)
            indices.push(a);
            indices.push(c);
            indices.push(b);
            indices.push(b);
            indices.push(c);
            indices.push(d);
        }
    }

    (verts, indices)
}

// ---------- 2. 3D Surface-Normal Beacons on the Orbital Globe ----------

fn tangent_basis(n: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let ref_up = if n[1].abs() > 0.92 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let t = normalize(cross(ref_up, n));
    let b = normalize(cross(n, t));
    (t, b)
}

fn push_oriented_cone(
    out: &mut Vec<SceneVertex>,
    base: [f32; 3],
    up: [f32; 3],
    t: [f32; 3],
    b: [f32; 3],
    radius: f32,
    height: f32,
    sides: usize,
    col: [f32; 3],
    anim: f32,
) {
    let apex = add(base, scale(up, height));
    for i in 0..sides {
        let a0 = (i as f32 / sides as f32) * 2.0 * PI;
        let a1 = ((i + 1) as f32 / sides as f32) * 2.0 * PI;
        let p0 = add(base, add(scale(t, a0.cos() * radius), scale(b, a0.sin() * radius)));
        let p1 = add(base, add(scale(t, a1.cos() * radius), scale(b, a1.sin() * radius)));
        let shade = 0.88 + 0.16 * (i % 2) as f32;
        push_tri(out, p0, p1, apex, [col[0] * shade, col[1] * shade, col[2] * shade], anim);
    }
}

/// Builds real 3D low-poly hexagonal sanctuary pedestals + pine crowns & flickering wildfire cones
/// standing perpendicular to the Earth's real surface (sized sleekly for crisp orbital & regional views).
pub fn build_globe_markers_mesh(markers: &[GlobeMarker], selected_lat: f64, selected_lng: f64) -> Vec<SceneVertex> {
    let mut out = Vec::with_capacity(markers.len() * 140 + 160);

    for (idx, m) in markers.iter().enumerate() {
        let n = lat_lng_to_unit_vec(m.lat, m.lng);
        let (t, b) = tangent_basis(n);
        let surf = scale(n, 1.006);

        if m.kind < 1.5 {
            // Living Sanctuary: compact architectural hexagonal emerald pedestal + miniature pine spires
            let ped_r = 0.012 + (m.tier as f32) * 0.002;
            let ped_h = 0.009 + (m.tier as f32) * 0.002;
            let top = add(surf, scale(n, ped_h));
            for i in 0..6 {
                let a0 = (i as f32 / 6.0) * 2.0 * PI;
                let a1 = ((i + 1) as f32 / 6.0) * 2.0 * PI;
                let b0 = add(surf, add(scale(t, a0.cos() * ped_r), scale(b, a0.sin() * ped_r)));
                let b1 = add(surf, add(scale(t, a1.cos() * ped_r), scale(b, a1.sin() * ped_r)));
                let t0 = add(top, add(scale(t, a0.cos() * ped_r * 0.88), scale(b, a0.sin() * ped_r * 0.88)));
                let t1 = add(top, add(scale(t, a1.cos() * ped_r * 0.88), scale(b, a1.sin() * ped_r * 0.88)));
                push_quad(&mut out, b0, b1, t1, t0, [0.22, 0.56, 0.42], 0.0);
                push_tri(&mut out, top, t0, t1, [0.30, 0.80, 0.54], 0.0);
            }
            // Twin low-poly emerald tree spires rising from the pedestal
            let crown_h = 0.022 + (m.tier as f32) * 0.005;
            push_oriented_cone(&mut out, top, n, t, b, 0.011, crown_h * 0.65, 6, [0.14, 0.72, 0.44], 1.0);
            push_oriented_cone(
                &mut out,
                add(top, scale(n, crown_h * 0.34)),
                n,
                t,
                b,
                0.008,
                crown_h * 0.65,
                6,
                [0.26, 0.90, 0.56],
                1.0,
            );
            // Tiny side sprout for visual richness
            let side = add(top, scale(t, ped_r * 0.48));
            push_oriented_cone(&mut out, side, n, t, b, 0.0055, crown_h * 0.48, 5, [0.18, 0.78, 0.48], 1.0);
        } else {
            // Active NASA EONET Wildfire Pin: sleek flickering layered orange-crimson flame cones
            let base = scale(n, 1.008);
            let fh = 0.026 + (idx as f32 % 3.0) * 0.004;
            push_oriented_cone(&mut out, base, n, t, b, 0.013, fh, 6, [0.95, 0.28, 0.10], 2.0);
            push_oriented_cone(
                &mut out,
                add(base, scale(n, fh * 0.22)),
                n,
                t,
                b,
                0.008,
                fh * 0.92,
                5,
                [1.0, 0.72, 0.20],
                2.0,
            );
        }
    }

    // Crisp slender golden target ring around the selected coordinate
    let sn = lat_lng_to_unit_vec(selected_lat, selected_lng);
    let (st, sb) = tangent_basis(sn);
    let center = scale(sn, 1.015);
    let segs = 28usize;
    let r_in = 0.022;
    let r_out = 0.027;
    for i in 0..segs {
        let a0 = (i as f32 / segs as f32) * 2.0 * PI;
        let a1 = ((i + 1) as f32 / segs as f32) * 2.0 * PI;
        let d0 = add(scale(st, a0.cos()), scale(sb, a0.sin()));
        let d1 = add(scale(st, a1.cos()), scale(sb, a1.sin()));
        push_quad(
            &mut out,
            add(center, scale(d0, r_in)),
            add(center, scale(d1, r_in)),
            add(center, scale(d1, r_out)),
            add(center, scale(d0, r_out)),
            [0.98, 0.94, 0.56],
            3.0,
        );
    }

    out
}

// ---------- 3. Faceted Low-Poly 3D Local Sanctuary Diorama ----------

fn push_prism_y(
    out: &mut Vec<SceneVertex>,
    cx: f32,
    cz: f32,
    y_bot: f32,
    y_top: f32,
    r_bot: f32,
    r_top: f32,
    sides: usize,
    rot_offset: f32,
    top_col: [f32; 3],
    side_col: [f32; 3],
    anim: f32,
) {
    let top_c = [cx, y_top, cz];
    for i in 0..sides {
        let a0 = rot_offset + (i as f32 / sides as f32) * 2.0 * PI;
        let a1 = rot_offset + ((i + 1) as f32 / sides as f32) * 2.0 * PI;
        let b0 = [cx + a0.cos() * r_bot, y_bot, cz + a0.sin() * r_bot];
        let b1 = [cx + a1.cos() * r_bot, y_bot, cz + a1.sin() * r_bot];
        let t0 = [cx + a0.cos() * r_top, y_top, cz + a0.sin() * r_top];
        let t1 = [cx + a1.cos() * r_top, y_top, cz + a1.sin() * r_top];

        let facet = 0.90 + 0.14 * ((i as f32 * 1.9).sin() * 0.5 + 0.5);
        push_quad(
            out,
            b0,
            t0,
            t1,
            b1,
            [side_col[0] * facet, side_col[1] * facet, side_col[2] * facet],
            anim,
        );
        push_tri(out, top_c, t1, t0, top_col, anim);
    }
}

fn push_icosa_blob(
    out: &mut Vec<SceneVertex>,
    cx: f32,
    cy: f32,
    cz: f32,
    rx: f32,
    ry: f32,
    rz: f32,
    col: [f32; 3],
    seed: u32,
    anim: f32,
) {
    // Low-poly 2-ring faceted puff (8 sides x 3 bands = crisp stylized canopy crown!)
    let sides = 7usize;
    let rings: [(f32, f32); 4] = [
        (-0.85, 0.25),
        (-0.22, 0.98),
        (0.42, 0.88),
        (0.96, 0.20),
    ];
    let jitter = |k: u32| 0.86 + hash_u(seed.wrapping_mul(31).wrapping_add(k)) * 0.28;

    let mut ring_pts: Vec<Vec<[f32; 3]>> = Vec::with_capacity(rings.len());
    for (ri, &(y_off, rad)) in rings.iter().enumerate() {
        let mut pts = Vec::with_capacity(sides);
        for si in 0..sides {
            let a = (si as f32 / sides as f32) * 2.0 * PI + (ri as f32) * 0.42;
            let j = jitter((ri * 16 + si) as u32);
            pts.push([
                cx + a.cos() * rx * rad * j,
                cy + y_off * ry,
                cz + a.sin() * rz * rad * j,
            ]);
        }
        ring_pts.push(pts);
    }

    for ri in 0..rings.len() - 1 {
        let band_t = ri as f32 / (rings.len() - 2) as f32;
        let band_col = [
            col[0] * (0.76 + 0.34 * band_t),
            col[1] * (0.78 + 0.32 * band_t),
            col[2] * (0.78 + 0.28 * band_t),
        ];
        for si in 0..sides {
            let sn = (si + 1) % sides;
            let a = ring_pts[ri][si];
            let b = ring_pts[ri][sn];
            let c = ring_pts[ri + 1][sn];
            let d = ring_pts[ri + 1][si];
            push_quad(out, a, d, c, b, band_col, anim);
        }
    }
    let top_c = [cx, cy + ry * 1.04, cz];
    let last = &ring_pts[ring_pts.len() - 1];
    let top_col = [
        (col[0] * 1.18).min(1.0),
        (col[1] * 1.16).min(1.0),
        (col[2] * 1.08).min(1.0),
    ];
    for si in 0..sides {
        let sn = (si + 1) % sides;
        push_tri(out, top_c, last[sn], last[si], top_col, anim);
    }
}

fn push_cone_y(
    out: &mut Vec<SceneVertex>,
    cx: f32,
    y_bot: f32,
    cz: f32,
    radius: f32,
    height: f32,
    sides: usize,
    rot: f32,
    col: [f32; 3],
    anim: f32,
) {
    let apex = [cx, y_bot + height, cz];
    let bot_c = [cx, y_bot, cz];
    for i in 0..sides {
        let a0 = rot + (i as f32 / sides as f32) * 2.0 * PI;
        let a1 = rot + ((i + 1) as f32 / sides as f32) * 2.0 * PI;
        let p0 = [cx + a0.cos() * radius, y_bot, cz + a0.sin() * radius];
        let p1 = [cx + a1.cos() * radius, y_bot, cz + a1.sin() * radius];
        let shade = 0.88 + 0.16 * (i % 2) as f32;
        push_tri(out, p0, apex, p1, [col[0] * shade, col[1] * shade, col[2] * shade], anim);
        push_tri(out, bot_c, p0, p1, [col[0] * 0.65, col[1] * 0.65, col[2] * 0.65], anim);
    }
}

fn push_biome_tree(
    out: &mut Vec<SceneVertex>,
    biome_code: u8,
    x: f32,
    y: f32,
    z: f32,
    scale_f: f32,
    seed: u32,
    stress: f32,
) {
    let rot = hash_u(seed) * 2.0 * PI;
    let trunk_brown = [0.36, 0.25, 0.16];
    let dark_bark = [0.28, 0.20, 0.14];
    let dry_tint = [0.58, 0.44, 0.24];

    let blend_stress = |c: [f32; 3]| lerp3(c, dry_tint, stress * 0.48);

    match biome_code {
        // 0: Tropical Agroforest — tall emergent canopy + slender giant bamboo stalks
        0 => {
            let th = 0.40 * scale_f;
            push_prism_y(out, x, z, y - 0.02, y + th, 0.045 * scale_f, 0.028 * scale_f, 5, rot, trunk_brown, trunk_brown, 0.0);
            push_icosa_blob(out, x, y + th + 0.08 * scale_f, z, 0.21 * scale_f, 0.14 * scale_f, 0.20 * scale_f, blend_stress([0.14, 0.48, 0.24]), seed, 1.0);
            push_icosa_blob(
                out,
                x + 0.09 * scale_f * rot.cos(),
                y + th + 0.02 * scale_f,
                z + 0.09 * scale_f * rot.sin(),
                0.13 * scale_f,
                0.10 * scale_f,
                0.13 * scale_f,
                blend_stress([0.20, 0.58, 0.28]),
                seed + 7,
                1.0,
            );
        }
        // 1: Coastal Mangrove — arched stilt roots above delta water + glossy sea-emerald crown
        1 => {
            let root_h = 0.18 * scale_f;
            for k in 0..4 {
                let a = rot + k as f32 * (PI * 0.5);
                let rx = x + a.cos() * 0.075 * scale_f;
                let rz = z + a.sin() * 0.075 * scale_f;
                push_prism_y(out, rx, rz, y - 0.08, y + root_h * 0.72, 0.018 * scale_f, 0.012 * scale_f, 4, a, dark_bark, dark_bark, 0.0);
            }
            push_prism_y(out, x, z, y + 0.02, y + root_h + 0.12 * scale_f, 0.032 * scale_f, 0.024 * scale_f, 5, rot, dark_bark, dark_bark, 0.0);
            push_icosa_blob(out, x, y + root_h + 0.19 * scale_f, z, 0.19 * scale_f, 0.13 * scale_f, 0.18 * scale_f, blend_stress([0.12, 0.50, 0.34]), seed, 1.0);
        }
        // 2: Mediterranean Cork Oak — warm sun-baked bark + wide gnarled olive-green crown
        2 => {
            let th = 0.24 * scale_f;
            push_prism_y(out, x, z, y - 0.02, y + th, 0.048 * scale_f, 0.036 * scale_f, 6, rot, [0.44, 0.30, 0.20], [0.44, 0.30, 0.20], 0.0);
            push_icosa_blob(out, x, y + th + 0.07 * scale_f, z, 0.23 * scale_f, 0.11 * scale_f, 0.21 * scale_f, blend_stress([0.32, 0.48, 0.26]), seed, 1.0);
        }
        // 3: Temperate Broadleaf — layered oak & warm sunlit maple tones
        3 => {
            let th = 0.28 * scale_f;
            push_prism_y(out, x, z, y - 0.02, y + th, 0.040 * scale_f, 0.026 * scale_f, 5, rot, trunk_brown, trunk_brown, 0.0);
            let is_maple = hash_u(seed + 19) > 0.68;
            let base_c = if is_maple { [0.68, 0.44, 0.18] } else { [0.22, 0.52, 0.26] };
            push_icosa_blob(out, x, y + th + 0.09 * scale_f, z, 0.17 * scale_f, 0.16 * scale_f, 0.17 * scale_f, blend_stress(base_c), seed, 1.0);
        }
        // 4: Boreal Taiga — sharp multi-tier spruce/conifer spires
        4 => {
            let th = 0.14 * scale_f;
            push_prism_y(out, x, z, y - 0.02, y + th, 0.030 * scale_f, 0.022 * scale_f, 5, rot, dark_bark, dark_bark, 0.0);
            push_cone_y(out, x, y + th * 0.7, z, 0.16 * scale_f, 0.26 * scale_f, 6, rot, blend_stress([0.12, 0.34, 0.26]), 1.0);
            push_cone_y(out, x, y + th * 0.7 + 0.16 * scale_f, z, 0.125 * scale_f, 0.24 * scale_f, 6, rot + 0.5, blend_stress([0.16, 0.42, 0.30]), 1.0);
            push_cone_y(out, x, y + th * 0.7 + 0.31 * scale_f, z, 0.085 * scale_f, 0.18 * scale_f, 6, rot + 1.0, blend_stress([0.22, 0.48, 0.36]), 1.0);
        }
        // 5: Dryland Savanna — tall slender trunk + crisp flat umbrella acacia crown
        5 => {
            let th = 0.34 * scale_f;
            push_prism_y(out, x, z, y - 0.02, y + th, 0.028 * scale_f, 0.018 * scale_f, 5, rot, [0.42, 0.32, 0.22], [0.42, 0.32, 0.22], 0.0);
            push_prism_y(
                out,
                x,
                z,
                y + th - 0.01,
                y + th + 0.08 * scale_f,
                0.24 * scale_f,
                0.19 * scale_f,
                7,
                rot,
                blend_stress([0.38, 0.52, 0.24]),
                blend_stress([0.28, 0.40, 0.18]),
                1.0,
            );
        }
        // 6: Alpine Montane — tall snow-frosted cedar spires
        _ => {
            let th = 0.15 * scale_f;
            push_prism_y(out, x, z, y - 0.02, y + th, 0.032 * scale_f, 0.022 * scale_f, 5, rot, dark_bark, dark_bark, 0.0);
            push_cone_y(out, x, y + th * 0.75, z, 0.16 * scale_f, 0.26 * scale_f, 6, rot, blend_stress([0.14, 0.38, 0.30]), 1.0);
            push_cone_y(out, x, y + th * 0.75 + 0.17 * scale_f, z, 0.115 * scale_f, 0.22 * scale_f, 6, rot + 0.5, blend_stress([0.20, 0.46, 0.36]), 1.0);
            push_cone_y(out, x, y + th * 0.75 + 0.31 * scale_f, z, 0.070 * scale_f, 0.14 * scale_f, 6, rot + 1.0, [0.84, 0.90, 0.92], 1.0);
        }
    }
}

fn push_acoustic_pod(out: &mut Vec<SceneVertex>, x: f32, y: f32, z: f32) {
    // Upcycled solar acoustic guard tower: concrete pad + mast + angled solar panel + glowing beacon
    push_prism_y(out, x, z, y - 0.02, y + 0.04, 0.10, 0.08, 6, 0.0, [0.36, 0.42, 0.44], [0.26, 0.32, 0.34], 0.0);
    push_prism_y(out, x, z, y + 0.04, y + 0.46, 0.022, 0.018, 6, 0.0, [0.72, 0.78, 0.80], [0.58, 0.65, 0.68], 0.0);
    // Angled solar panel plate
    push_quad(
        out,
        [x - 0.11, y + 0.30, z - 0.06],
        [x + 0.11, y + 0.30, z - 0.06],
        [x + 0.11, y + 0.38, z + 0.08],
        [x - 0.11, y + 0.38, z + 0.08],
        [0.14, 0.52, 0.72],
        0.0,
    );
    // Glowing sensor dome
    push_prism_y(out, x, z, y + 0.46, y + 0.53, 0.048, 0.020, 6, 0.0, [0.28, 0.95, 0.84], [0.18, 0.82, 0.68], 3.0);
}

fn push_wildfire_cluster(out: &mut Vec<SceneVertex>, x: f32, y: f32, z: f32, seed: u32) {
    for k in 0..4 {
        let a = hash_u(seed + k * 11) * 2.0 * PI;
        let r = if k == 0 { 0.0 } else { 0.16 + hash_u(seed + k * 17) * 0.24 };
        let fx = x + a.cos() * r;
        let fz = z + a.sin() * r;
        let h = 0.28 + hash_u(seed + k * 23) * 0.26;
        push_cone_y(out, fx, y, fz, 0.12, h, 5, a, [0.96, 0.28, 0.09], 2.0);
        push_cone_y(out, fx, y + h * 0.22, fz, 0.075, h * 0.85, 5, a + 0.6, [1.0, 0.74, 0.22], 2.0);
    }
    // Charred low stumps
    push_prism_y(out, x - 0.22, z + 0.18, y - 0.01, y + 0.08, 0.05, 0.04, 5, 0.3, [0.22, 0.18, 0.16], [0.18, 0.14, 0.12], 0.0);
}

fn push_corridor_bridge(out: &mut Vec<SceneVertex>, p0: [f32; 3], p1: [f32; 3]) {
    let dir_x = p1[0] - p0[0];
    let dir_z = p1[2] - p0[2];
    let len = (dir_x * dir_x + dir_z * dir_z).sqrt();
    if len < 0.2 {
        return;
    }
    let ux = dir_x / len;
    let uz = dir_z / len;
    // Span strictly across the hex border gap (never cutting through interior trees or acoustic pod!)
    let edge_inset = 0.68_f32;
    let e0 = [p0[0] + ux * edge_inset, p0[1], p0[2] + uz * edge_inset];
    let e1 = [p1[0] - ux * edge_inset, p1[1], p1[2] - uz * edge_inset];
    let hw = 0.068_f32;
    let nx = -uz * hw;
    let nz = ux * hw;
    let y_top = e0[1].max(e1[1]) + 0.008;
    let y_bot = y_top - 0.032;

    let deck_col = [0.64, 0.48, 0.30];
    let rail_col = [0.46, 0.32, 0.20];
    let a = [e0[0] + nx, y_top, e0[2] + nz];
    let b = [e0[0] - nx, y_top, e0[2] - nz];
    let c = [e1[0] - nx, y_top, e1[2] - nz];
    let d = [e1[0] + nx, y_top, e1[2] + nz];
    push_quad(out, a, d, c, b, deck_col, 0.0);

    // Side plank fascia so bridge reads cleanly in 3D from low angles
    let ab = [e0[0] + nx, y_bot, e0[2] + nz];
    let bb = [e0[0] - nx, y_bot, e0[2] - nz];
    let cb = [e1[0] - nx, y_bot, e1[2] - nz];
    let db = [e1[0] + nx, y_bot, e1[2] + nz];
    push_quad(out, ab, a, d, db, rail_col, 0.0);
    push_quad(out, b, bb, cb, c, rail_col, 0.0);

    // Twin raised side curbs
    let rw = 0.015_f32;
    let rh = 0.022_f32;
    let rx = -uz * (hw - rw);
    let rz = ux * (hw - rw);
    for (sx, sz) in [(nx, nz), (-nx, -nz)] {
        let sign = if sx * rx + sz * rz >= 0.0 { 1.0 } else { -1.0 };
        let ix = rx * sign;
        let iz = rz * sign;
        push_quad(
            out,
            [e0[0] + sx, y_top + rh, e0[2] + sz],
            [e1[0] + sx, y_top + rh, e1[2] + sz],
            [e1[0] + ix, y_top + rh, e1[2] + iz],
            [e0[0] + ix, y_top + rh, e0[2] + iz],
            [0.74, 0.56, 0.36],
            0.0,
        );
    }
}

fn push_meadow_tuft(out: &mut Vec<SceneVertex>, x: f32, y: f32, z: f32, seed: u32, stress: f32) {
    let flower_col = if stress > 0.5 {
        [0.64, 0.50, 0.30]
    } else if hash_u(seed + 5) > 0.45 {
        [0.92, 0.84, 0.42]
    } else {
        [0.86, 0.62, 0.72]
    };
    push_icosa_blob(out, x, y + 0.032, z, 0.055, 0.036, 0.055, lerp3([0.28, 0.56, 0.28], [0.58, 0.48, 0.28], stress * 0.6), seed, 1.0);
    push_icosa_blob(out, x + 0.03, y + 0.058, z - 0.02, 0.024, 0.020, 0.024, flower_col, seed + 3, 1.0);
}

/// Builds the full 37-hex sculpted real-elevation local sanctuary diorama!
pub fn build_diorama_scene(
    dem: &LocalDemGrid,
    is_wildfire_focus: bool,
    overshoot_ratio: f32,
) -> DioramaMesh {
    let stress = (overshoot_ratio / 1.25).clamp(0.0, 1.0);
    let biome = dem.biome_code;
    let mut vertices = Vec::with_capacity(14_000);
    let mut hexes = Vec::with_capacity(37);

    // Flat-top axial hex coords for radius 3 (37 hexes = center + 3 cooperative rings!)
    let sqrt3 = 3.0_f32.sqrt();
    let hex_size = HEX_STEP_SPACING;
    let deg_per_unit = 0.0082_f64; // ~0.9 km spacing (H3 Res-8 neighborhood scale)

    // Biome-tuned ground & cliff palette (clean editorial Monument Valley / Dorfromantik harmony)
    let (lush_top, meadow_top, cliff_col, water_col, water_y) = match biome {
        0 => ([0.20, 0.50, 0.28], [0.38, 0.54, 0.30], [0.38, 0.28, 0.21], [0.14, 0.44, 0.48], 0.28),
        1 => ([0.18, 0.50, 0.34], [0.38, 0.54, 0.36], [0.34, 0.30, 0.24], [0.16, 0.54, 0.56], 0.33),
        2 => ([0.34, 0.52, 0.28], [0.64, 0.58, 0.38], [0.58, 0.42, 0.30], [0.18, 0.48, 0.58], 0.26),
        3 => ([0.26, 0.52, 0.28], [0.48, 0.58, 0.36], [0.44, 0.36, 0.28], [0.18, 0.46, 0.56], 0.27),
        4 => ([0.18, 0.42, 0.32], [0.36, 0.48, 0.38], [0.38, 0.40, 0.40], [0.16, 0.40, 0.52], 0.27),
        5 => ([0.42, 0.52, 0.26], [0.72, 0.60, 0.36], [0.60, 0.42, 0.28], [0.22, 0.50, 0.52], 0.22),
        _ => ([0.22, 0.48, 0.34], [0.48, 0.54, 0.44], [0.52, 0.52, 0.50], [0.22, 0.50, 0.62], 0.26),
    };

    let dry_soil = [0.66, 0.50, 0.32];
    let charred_top = [0.26, 0.22, 0.20];
    let base_skirt_y = -0.75;

    let mut coord_to_idx: Vec<((i32, i32), [f32; 3], HexKind)> = Vec::with_capacity(37);

    for q in -3..=3_i32 {
        for r in -3..=3_i32 {
            let s = -q - r;
            if s.abs() > 3 {
                continue;
            }
            let ring = q.abs().max(r.abs()).max(s.abs());
            let cx = hex_size * (1.5 * q as f32);
            let cz = hex_size * (sqrt3 * 0.5 * q as f32 + sqrt3 * r as f32);
            let raw_y = dem.sample_diorama_y(cx, cz);
            let elev_m = dem
                .sample_norm((cx / 7.8 + 0.5).clamp(0.0, 1.0), (cz / 7.8 + 0.5).clamp(0.0, 1.0))
                .round() as i32;
            let lat = dem.center_lat - (cz as f64) * deg_per_unit;
            let lng = dem.center_lng + (cx as f64) * deg_per_unit;
            let seed = ((q + 17) as u32)
                .wrapping_mul(73_856_093)
                ^ ((r + 31) as u32).wrapping_mul(19_349_663)
                ^ ((biome as u32).wrapping_add(1).wrapping_mul(83_492_791));

            let is_channel = raw_y <= water_y && ring >= 1;
            let kind = if ring == 0 {
                if is_wildfire_focus { HexKind::WildfireFront } else { HexKind::ForestOwner }
            } else if is_channel {
                HexKind::Water
            } else if is_wildfire_focus && ring == 1 && (q + r * 2).abs() % 2 == 0 {
                HexKind::WildfireFront
            } else if !is_wildfire_focus && ring == 1 && (q == 1 || r == -1 || (q == -1 && r == 1)) {
                HexKind::ForestNeighbor
            } else if ring == 2 && stress > 0.55 && hash_u(seed + 5) > 0.55 {
                HexKind::WildfireFront
            } else if ring == 2 && hash_u(seed + 3) > 0.48 {
                HexKind::ForestNeighbor
            } else {
                HexKind::UnclaimedMeadow
            };

            let tier = match kind {
                HexKind::ForestOwner => 3,
                HexKind::ForestNeighbor => 2,
                _ => 1,
            };

            let top_y = match kind {
                HexKind::Water => water_y - 0.14,
                HexKind::ForestOwner => raw_y.max(water_y + 0.18),
                HexKind::ForestNeighbor => raw_y.max(water_y + 0.12),
                _ => raw_y.max(water_y + 0.06),
            };

            let hex_top_col = match kind {
                HexKind::Water => [0.22, 0.36, 0.38],
                HexKind::ForestOwner => lerp3(lush_top, dry_soil, stress * 0.18),
                HexKind::ForestNeighbor => lerp3(lush_top, dry_soil, stress * 0.25),
                HexKind::UnclaimedMeadow => lerp3(meadow_top, dry_soil, stress * 0.65),
                HexKind::WildfireFront => charred_top,
            };

            // Beveled hexagonal terrain tile prism!
            push_prism_y(
                &mut vertices,
                cx,
                cz,
                base_skirt_y,
                top_y,
                HEX_OUTER_RADIUS * 1.01,
                HEX_OUTER_RADIUS,
                6,
                0.0,
                hex_top_col,
                cliff_col,
                0.0,
            );
            // Inner lush raised bevel terrace pad on living sanctuaries
            if matches!(kind, HexKind::ForestOwner | HexKind::ForestNeighbor) {
                push_prism_y(
                    &mut vertices,
                    cx,
                    cz,
                    top_y - 0.01,
                    top_y + 0.035,
                    HEX_OUTER_RADIUS * 0.88,
                    HEX_OUTER_RADIUS * 0.82,
                    6,
                    0.0,
                    lerp3(hex_top_col, [0.34, 0.68, 0.38], 0.22),
                    lerp3(cliff_col, hex_top_col, 0.35),
                    0.0,
                );
            }

            let surface_y = if matches!(kind, HexKind::ForestOwner | HexKind::ForestNeighbor) {
                top_y + 0.035
            } else {
                top_y
            };

            // Populate lush multi-tree clusters & storytelling eco-props per hex!
            match kind {
                HexKind::ForestOwner => {
                    // Dense hero canopy sanctuary + Solar Acoustic Guard Pod!
                    let tree_count = 13usize;
                    for ti in 0..tree_count {
                        let a = hash_u(seed + (ti as u32) * 17) * 2.0 * PI;
                        let rad = 0.16 + hash_u(seed + (ti as u32) * 29).sqrt() * 0.56;
                        let tx = cx + a.cos() * rad;
                        let tz = cz + a.sin() * rad;
                        let sc = 0.78 + hash_u(seed + (ti as u32) * 41) * 0.44;
                        push_biome_tree(&mut vertices, biome, tx, surface_y, tz, sc, seed + (ti as u32) * 13, stress);
                    }
                    push_acoustic_pod(&mut vertices, cx, surface_y, cz);
                }
                HexKind::ForestNeighbor => {
                    let tree_count = 8usize;
                    for ti in 0..tree_count {
                        let a = hash_u(seed + (ti as u32) * 19) * 2.0 * PI;
                        let rad = 0.12 + hash_u(seed + (ti as u32) * 31).sqrt() * 0.56;
                        let tx = cx + a.cos() * rad;
                        let tz = cz + a.sin() * rad;
                        let sc = 0.66 + hash_u(seed + (ti as u32) * 47) * 0.38;
                        push_biome_tree(&mut vertices, biome, tx, surface_y, tz, sc, seed + (ti as u32) * 11, stress);
                    }
                }
                HexKind::UnclaimedMeadow => {
                    // A couple of pioneer saplings + rocks inviting restoration
                    let sap_count = if hash_u(seed + 7) > 0.35 { 2 } else { 1 };
                    for ti in 0..sap_count {
                        let a = hash_u(seed + (ti as u32) * 23) * 2.0 * PI;
                        let rad = 0.18 + hash_u(seed + (ti as u32) * 37) * 0.36;
                        push_biome_tree(
                            &mut vertices,
                            biome,
                            cx + a.cos() * rad,
                            surface_y,
                            cz + a.sin() * rad,
                            0.52,
                            seed + (ti as u32) * 9,
                            stress.max(0.25),
                        );
                    }
                    // Subtle granite stone + tiny wildflower shrub tufts
                    push_icosa_blob(
                        &mut vertices,
                        cx - 0.24,
                        surface_y + 0.04,
                        cz + 0.18,
                        0.11,
                        0.07,
                        0.09,
                        [0.54, 0.54, 0.52],
                        seed + 99,
                        0.0,
                    );
                    push_meadow_tuft(&mut vertices, cx + 0.26, surface_y, cz - 0.22, seed + 41, stress);
                    if hash_u(seed + 53) > 0.4 {
                        push_meadow_tuft(&mut vertices, cx - 0.08, surface_y, cz - 0.34, seed + 61, stress);
                    }
                }
                HexKind::WildfireFront => {
                    push_wildfire_cluster(&mut vertices, cx, surface_y, cz, seed);
                }
                HexKind::Water => {
                    // Translucent-styled shallow shimmering water hex cap
                    push_prism_y(
                        &mut vertices,
                        cx,
                        cz,
                        water_y - 0.03,
                        water_y,
                        HEX_OUTER_RADIUS * 1.02,
                        HEX_OUTER_RADIUS * 1.02,
                        6,
                        0.0,
                        water_col,
                        water_col,
                        4.0,
                    );
                    // Coastal mangroves sprout stilt roots right inside tidal delta channels!
                    if biome == 1 && hash_u(seed + 11) > 0.45 {
                        push_biome_tree(&mut vertices, 1, cx + 0.15, water_y - 0.02, cz - 0.10, 0.72, seed + 5, stress);
                    }
                }
            }

            coord_to_idx.push(((q, r), [cx, surface_y, cz], kind));
            hexes.push(DioramaHexMeta {
                q,
                r,
                center_x: cx,
                center_z: cz,
                top_y: surface_y,
                lat,
                lng,
                elev_m,
                kind,
                tier,
            });
        }
    }

    // Build warm timber wildlife corridor bridges connecting adjacent living forest hexes!
    let dirs = [(1, 0), (0, 1), (-1, 1)];
    for &((q, r), p0, k0) in &coord_to_idx {
        if !matches!(k0, HexKind::ForestOwner | HexKind::ForestNeighbor) {
            continue;
        }
        for (dq, dr) in dirs {
            if let Some(&(_, p1, k1)) = coord_to_idx.iter().find(|(c, _, _)| *c == (q + dq, r + dr))
                && matches!(k1, HexKind::ForestOwner | HexKind::ForestNeighbor)
            {
                push_corridor_bridge(&mut vertices, p0, p1);
            }
        }
    }

    // Sculpted tabletop diorama sea bezel hugging the 37-hex cluster cleanly (radius ~6.62)
    let rim_col = lerp3(water_col, [0.12, 0.28, 0.34], 0.48);
    push_prism_y(
        &mut vertices,
        0.0,
        0.0,
        base_skirt_y - 0.22,
        water_y - 0.15,
        6.68,
        6.56,
        12,
        PI / 12.0,
        rim_col,
        [0.09, 0.19, 0.23],
        4.0,
    );
    // Subtle dark slate geological underside plinth for architectural tabletop silhouette
    push_prism_y(
        &mut vertices,
        0.0,
        0.0,
        base_skirt_y - 0.38,
        base_skirt_y - 0.21,
        6.45,
        6.72,
        12,
        PI / 12.0,
        [0.10, 0.14, 0.16],
        [0.07, 0.10, 0.12],
        0.0,
    );

    DioramaMesh {
        vertices,
        hexes,
        water_y,
    }
}

/// Ray-intersects a click `(px, py)` against the horizontal diorama hex plane and picks the nearest hex!
pub fn pick_diorama_hex(
    ray_origin: [f32; 3],
    ray_dir: [f32; 3],
    hexes: &[DioramaHexMeta],
) -> Option<usize> {
    if ray_dir[1].abs() < 1e-4 {
        return None;
    }
    let plane_y = 0.55;
    let t = (plane_y - ray_origin[1]) / ray_dir[1];
    if t <= 0.0 {
        return None;
    }
    let hx = ray_origin[0] + ray_dir[0] * t;
    let hz = ray_origin[2] + ray_dir[2] * t;
    let mut best: Option<(usize, f32)> = None;
    for (idx, h) in hexes.iter().enumerate() {
        let d = (hx - h.center_x).hypot(hz - h.center_z);
        if d <= HEX_OUTER_RADIUS * 1.05 && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((idx, d));
        }
    }
    best.map(|(i, _)| i)
}

#[allow(dead_code)]
fn _keep_dot_used() {
    let _ = dot([1.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
}
