//! Custom cross-platform WGSL 3D WGS84 Biosphere Earth renderer embedded inside Rune's
//! GPU render pass via `rune::compose::Compositor` at `rune::effect(GLOBE_SLOT)`.
//!
//! Uses standard `@group(0) @binding(0) var<uniform>` buffers (zero `IMMEDIATES` or storage
//! texture extensions required) so it runs cleanly on:
//!   1. Windows (DX12)
//!   2. Linux (Vulkan hardware & Mesa Lavapipe headless software rendering)
//!   3. macOS (Metal)
//!   4. Web (WASM + WebGPU) & Mobile (iOS / Android)

use std::collections::HashMap;
use std::f32::consts::PI;

use bytemuck::{Pod, Zeroable};
use rune::compose::{Compositor, DeviceKey, Frame};

pub const GLOBE_SLOT: u32 = 42;
pub const MAX_GPU_MARKERS: usize = 32;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GlobeUniforms {
    /// `[x - origin_x, y - origin_y, width, height]` in physical target pixels.
    rect: [f32; 4],
    /// `[target_width, target_height, encoded_srgb_flag, time_sec]`.
    viewport_time: [f32; 4],
    /// `[yaw_rad, pitch_rad, zoom, overshoot_ratio]`.
    camera_reality: [f32; 4],
    /// `[erosion_mult, selected_lat_rad, selected_lng_rad, marker_count_f32]`.
    selection: [f32; 4],
    /// Up to 32 live Earth markers: `[lat_rad, lng_rad, kind (1=forest, 2=wildfire), intensity]`.
    markers: [[f32; 4]; MAX_GPU_MARKERS],
}

const GLOBE_WGSL: &str = r#"
struct GlobeUniforms {
    rect: vec4<f32>,
    viewport_time: vec4<f32>,
    camera_reality: vec4<f32>,
    selection: vec4<f32>,
    markers: array<vec4<f32>, 32>,
}

@group(0) @binding(0) var<uniform> u: GlobeUniforms;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) idx: u32) -> VsOut {
    let corner = vec2<f32>(f32(idx & 1u), f32(idx >> 1u));
    let px = u.rect.xy + corner * u.rect.zw;
    let ndc = (px / max(u.viewport_time.xy, vec2<f32>(1.0, 1.0))) * 2.0 - 1.0;
    return VsOut(vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0), corner);
}

fn hash3(p: vec3<f32>) -> f32 {
    let q = fract(p * 0.3183099 + vec3<f32>(0.11, 0.17, 0.23));
    let r = q * (q + vec3<f32>(19.19, 47.37, 29.71));
    return fract((r.x + r.y) * r.z);
}

fn noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    let n000 = hash3(i + vec3<f32>(0.0, 0.0, 0.0));
    let n100 = hash3(i + vec3<f32>(1.0, 0.0, 0.0));
    let n010 = hash3(i + vec3<f32>(0.0, 1.0, 0.0));
    let n110 = hash3(i + vec3<f32>(1.0, 1.0, 0.0));
    let n001 = hash3(i + vec3<f32>(0.0, 0.0, 1.0));
    let n101 = hash3(i + vec3<f32>(1.0, 0.0, 1.0));
    let n011 = hash3(i + vec3<f32>(0.0, 1.0, 1.0));
    let n111 = hash3(i + vec3<f32>(1.0, 1.0, 1.0));
    let nx00 = mix(n000, n100, s.x);
    let nx10 = mix(n010, n110, s.x);
    let nx01 = mix(n001, n101, s.x);
    let nx11 = mix(n011, n111, s.x);
    let nxy0 = mix(nx00, nx10, s.y);
    let nxy1 = mix(nx01, nx11, s.y);
    return mix(nxy0, nxy1, s.z);
}

fn fbm(p: vec3<f32>) -> f32 {
    var acc = 0.0;
    var amp = 0.52;
    var freq = p;
    for (var i = 0; i < 4; i = i + 1) {
        acc = acc + amp * noise3(freq);
        freq = freq * 2.07 + vec3<f32>(1.7, 3.1, 2.3);
        amp = amp * 0.5;
    }
    return acc;
}

fn lat_lng_to_unit(lat: f32, lng: f32) -> vec3<f32> {
    let clat = cos(lat);
    return vec3<f32>(clat * cos(lng), sin(lat), clat * sin(lng));
}

fn gaussian_blob(p: vec3<f32>, lat_deg: f32, lng_deg: f32, spread: f32) -> f32 {
    let c = lat_lng_to_unit(radians(lat_deg), radians(lng_deg));
    let d = length(p - c);
    return exp(-(d * d) / (spread * spread));
}

// Lightweight analytical continental silhouette (~12 lobes + procedural coastline detail)
// so the globe recognizes Americas, Eurasia, Africa, SE Asia, Australia & Greenland at 0 KB asset cost.
fn continent_field(p: vec3<f32>) -> f32 {
    var h = 0.0;
    // South America
    h = h + 0.95 * gaussian_blob(p, -12.0, -58.0, 0.42);
    h = h + 0.65 * gaussian_blob(p, -34.0, -65.0, 0.28);
    // North America
    h = h + 0.95 * gaussian_blob(p, 44.0, -100.0, 0.52);
    h = h + 0.62 * gaussian_blob(p, 24.0, -102.0, 0.26);
    h = h + 0.60 * gaussian_blob(p, 62.0, -145.0, 0.28);
    // Greenland
    h = h + 0.72 * gaussian_blob(p, 72.0, -40.0, 0.24);
    // Africa
    h = h + 1.05 * gaussian_blob(p, 10.0, 18.0, 0.48);
    h = h + 0.85 * gaussian_blob(p, -16.0, 24.0, 0.36);
    // Europe
    h = h + 0.82 * gaussian_blob(p, 49.0, 14.0, 0.34);
    h = h + 0.60 * gaussian_blob(p, 62.0, 22.0, 0.24);
    // Asia & SE Asia
    h = h + 1.15 * gaussian_blob(p, 52.0, 88.0, 0.62);
    h = h + 0.92 * gaussian_blob(p, 27.0, 96.0, 0.40);
    h = h + 0.72 * gaussian_blob(p, 12.0, 105.0, 0.24);
    h = h + 0.68 * gaussian_blob(p, 36.0, 138.0, 0.17);
    h = h + 0.75 * gaussian_blob(p, 22.0, 78.0, 0.25);
    // Australia
    h = h + 0.92 * gaussian_blob(p, -25.0, 134.0, 0.34);
    // Antarctica ring
    h = h + 0.88 * smoothstep(-0.84, -0.96, p.y);

    let detail = fbm(p * 4.2) * 0.42 + fbm(p * 9.5) * 0.14;
    return h + detail - 0.76;
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    let time = u.viewport_time.w;
    let overshoot = clamp(u.camera_reality.w, 0.0, 1.8);
    let stress = clamp(overshoot / 1.25, 0.0, 1.0);
    let aspect = u.rect.z / max(u.rect.w, 1.0);
    let p_ndc = (in.uv * 2.0 - 1.0) * vec2<f32>(aspect, -1.0);

    // Subtle deep orbital space background + stars
    let bg_grad = mix(
        vec3<f32>(0.024, 0.045, 0.056),
        vec3<f32>(0.045, 0.075, 0.082),
        clamp(1.0 - length(p_ndc) * 0.55, 0.0, 1.0),
    );
    let bg_stress = mix(bg_grad, vec3<f32>(0.11, 0.045, 0.032), stress * 0.55);

    let star_uv = (in.uv * vec2<f32>(aspect, 1.0)) * 72.0;
    let star_cell = floor(star_uv);
    let star_local = fract(star_uv) - vec2<f32>(0.5, 0.5);
    let star_rnd = hash3(vec3<f32>(star_cell, 7.0));
    let star_jitter = vec2<f32>(
        hash3(vec3<f32>(star_cell, 13.0)) - 0.5,
        hash3(vec3<f32>(star_cell, 29.0)) - 0.5,
    ) * 0.55;
    let star_dist = length(star_local - star_jitter);
    let star_dot = smoothstep(0.16, 0.02, star_dist);
    let star_twinkle = 0.55 + 0.45 * sin(time * 2.2 + star_rnd * 40.0);
    let star = select(0.0, star_dot * star_twinkle * 0.85, star_rnd > 0.968);
    var color = bg_stress + vec3<f32>(0.80, 0.93, 0.92) * star;

    // Camera ray setup
    let zoom = clamp(u.camera_reality.z, 1.55, 3.6);
    let cam_dist = zoom;
    let ro = vec3<f32>(0.0, 0.0, cam_dist);
    let rd = normalize(vec3<f32>(p_ndc * 0.62, -1.0));

    // Ray-sphere intersection against unit WGS84 sphere
    let b = dot(ro, rd);
    let c = dot(ro, ro) - 1.0;
    let disc = b * b - c;

    // Outer atmosphere aura even outside the limb
    let dist_from_center = length(p_ndc) * (cam_dist / 2.25);
    let halo_t = exp(-max(0.0, dist_from_center - 0.68) * 6.5);
    let harmony_atmo = vec3<f32>(0.14, 0.72, 0.58);
    let strain_atmo = vec3<f32>(0.95, 0.58, 0.16);
    let redline_atmo = vec3<f32>(0.96, 0.24, 0.14);
    let atmo_tint = select(
        mix(harmony_atmo, strain_atmo, clamp(overshoot / 0.45, 0.0, 1.0)),
        mix(strain_atmo, redline_atmo, clamp((overshoot - 0.45) / 0.85, 0.0, 1.0)),
        overshoot > 0.45,
    );
    color = color + atmo_tint * halo_t * (0.28 + stress * 0.24);

    if disc >= 0.0 {
        let t_hit = -b - sqrt(disc);
        let hit_cam = ro + rd * t_hit;
        let normal_cam = normalize(hit_cam);

        // Rotate hit point by orbital pitch (X) then yaw (Y) to Earth-fixed coordinates
        let yaw = u.camera_reality.x;
        let pitch = clamp(u.camera_reality.y, -1.25, 1.25);
        let cp = cos(pitch);
        let sp = sin(pitch);
        let cy = cos(yaw);
        let sy = sin(yaw);

        let p_pitch = vec3<f32>(
            hit_cam.x,
            hit_cam.y * cp - hit_cam.z * sp,
            hit_cam.y * sp + hit_cam.z * cp,
        );
        let world_p = normalize(vec3<f32>(
            p_pitch.x * cy + p_pitch.z * sy,
            p_pitch.y,
            -p_pitch.x * sy + p_pitch.z * cy,
        ));

        let abs_lat = abs(asin(clamp(world_p.y, -1.0, 1.0)));
        let lat_rad = asin(clamp(world_p.y, -1.0, 1.0));
        let lng_rad = atan2(world_p.z, world_p.x);

        let land_val = continent_field(world_p);
        let is_land = smoothstep(-0.025, 0.025, land_val);

        // Ocean shading (bathymetry + sunlit depth)
        let ocean_shallow = vec3<f32>(0.05, 0.26, 0.34);
        let ocean_deep = vec3<f32>(0.02, 0.11, 0.20);
        let shelf = smoothstep(-0.22, -0.01, land_val);
        let ocean_col = mix(ocean_deep, ocean_shallow, shelf);

        // Land climate biome palette (equatorial canopy -> arid belt -> temperate forest -> polar ice)
        let tropical = vec3<f32>(0.08, 0.38, 0.21);
        let savanna = vec3<f32>(0.42, 0.43, 0.23);
        let temperate = vec3<f32>(0.13, 0.42, 0.24);
        let boreal = vec3<f32>(0.10, 0.28, 0.22);
        let ice = vec3<f32>(0.84, 0.90, 0.92);

        let arid_band = exp(-pow((abs_lat - 0.46) / 0.17, 2.0)) * smoothstep(0.35, 0.65, fbm(world_p * 5.0));
        var land_col = mix(tropical, temperate, smoothstep(0.28, 0.72, abs_lat));
        land_col = mix(land_col, savanna, arid_band * 0.85);
        land_col = mix(land_col, boreal, smoothstep(0.82, 1.08, abs_lat));
        // Elevation ridges & snow peaks
        let mountain = smoothstep(0.22, 0.56, land_val);
        land_col = mix(land_col, vec3<f32>(0.44, 0.46, 0.42), mountain * 0.55);
        land_col = mix(land_col, ice, smoothstep(1.16, 1.34, abs_lat));

        // Reality Overshoot dries vulnerable non-corridor canopies toward ochre
        let drought_tint = vec3<f32>(0.54, 0.34, 0.18);
        land_col = mix(land_col, drought_tint, stress * 0.32 * (1.0 - smoothstep(1.12, 1.30, abs_lat)));

        var surf = mix(ocean_col, land_col, is_land);

        // Subtle lat/lng biosphere graticule lines
        let lat_grid = abs(fract(lat_rad / (3.14159265 / 12.0)) - 0.5);
        let lng_grid = abs(fract(lng_rad / (3.14159265 / 12.0)) - 0.5);
        let grid_line = smoothstep(0.475, 0.5, max(lat_grid, lng_grid));
        surf = mix(surf, vec3<f32>(0.24, 0.58, 0.48), grid_line * 0.10);

        // Drifting soft cloud veil
        let cloud_p = vec3<f32>(
            world_p.x * cos(time * 0.03) - world_p.z * sin(time * 0.03),
            world_p.y,
            world_p.x * sin(time * 0.03) + world_p.z * cos(time * 0.03),
        );
        let cloud_density = smoothstep(0.56, 0.80, fbm(cloud_p * 5.2 + vec3<f32>(2.1, 0.4, 1.3)));
        let cloud_col = mix(vec3<f32>(0.90, 0.95, 0.97), vec3<f32>(0.95, 0.72, 0.54), stress * 0.55);

        // Sun lighting + specular ocean glint
        let light_dir = normalize(vec3<f32>(0.65, 0.36, 0.67));
        let ndl = max(dot(normal_cam, light_dir), 0.0);
        let night_fill = 0.20;
        let diffuse = night_fill + ndl * 0.88;

        let view_dir = normalize(-rd);
        let half_v = normalize(light_dir + view_dir);
        let spec = pow(max(dot(normal_cam, half_v), 0.0), 36.0) * (1.0 - is_land) * 0.32;

        var lit = surf * diffuse + vec3<f32>(0.75, 0.92, 0.95) * spec;
        lit = mix(lit, cloud_col * (0.28 + ndl * 0.78), cloud_density * 0.36);

        // Live Guardian Forest Sanctuaries (emerald beacons + corridor ring)
        // and NASA EONET Wildfires (flickering crimson hotspots)
        let count = min(u32(u.selection.w + 0.5), 32u);
        for (var i = 0u; i < count; i = i + 1u) {
            let m = u.markers[i];
            let mp = lat_lng_to_unit(m.x, m.y);
            let d = length(world_p - mp);
            if m.z < 1.5 {
                // Living Forest Sanctuary: core canopy + pulsing corridor halo
                let core = smoothstep(0.052, 0.014, d);
                let ring_r = 0.068 + 0.014 * sin(time * 2.4 + f32(i));
                let ring = smoothstep(0.016, 0.002, abs(d - ring_r)) * 0.75;
                let canopy_glow = vec3<f32>(0.18, 0.96, 0.58) * (core * 1.15 + ring) * m.w;
                lit = lit + canopy_glow;
            } else {
                // Active NASA EONET Wildfire Pin: flickering ember + danger ring
                let pulse = 0.72 + 0.28 * sin(time * 5.2 + f32(i) * 1.7);
                let ember = smoothstep(0.048, 0.010, d) * pulse;
                let flare_r = 0.060 + 0.025 * fract(time * 0.55 + f32(i) * 0.23);
                let flare = smoothstep(0.014, 0.002, abs(d - flare_r)) * (0.55 + stress * 0.45);
                lit = lit + vec3<f32>(1.0, 0.30, 0.10) * (ember * 1.25 + flare) * m.w;
            }
        }

        // Selected target location crosshair reticle
        let sel_p = lat_lng_to_unit(u.selection.y, u.selection.z);
        let sel_d = length(world_p - sel_p);
        let reticle_ring = smoothstep(0.013, 0.003, abs(sel_d - 0.095));
        let reticle_dot = smoothstep(0.024, 0.008, sel_d);
        lit = lit + vec3<f32>(0.96, 0.98, 0.72) * (reticle_ring * 0.95 + reticle_dot * 0.7);

        // Fresnel atmospheric limb glow coupled directly to Reality Tether state!
        let fresnel = pow(1.0 - max(dot(normal_cam, view_dir), 0.0), 2.8);
        let storm_vein = select(
            0.0,
            smoothstep(0.55, 0.78, fbm(world_p * 7.5 + vec3<f32>(time * 0.25, 0.0, -time * 0.2))) * stress * 0.45,
            stress > 0.15,
        );
        lit = lit + atmo_tint * (fresnel * (0.68 + stress * 0.42) + storm_vein);

        // Anti-aliased limb blend against space halo
        let edge_aa = smoothstep(0.0, 0.045, sqrt(disc));
        color = mix(color, lit, edge_aa);
    }

    let clamped = clamp(color, vec3<f32>(0.0), vec3<f32>(1.0));
    let out_rgb = select(pow(clamped, vec3<f32>(2.2)), clamped, u.viewport_time.z > 0.5);
    return vec4<f32>(out_rgb, 1.0);
}
"#;

struct GlobeEngine {
    shader: rune_gpu::ShaderModule,
    bgl: rune_gpu::BindGroupLayout,
    uniforms: rune_gpu::Buffer,
    bind_group: rune_gpu::BindGroup,
    pipelines: HashMap<rune_gpu::TextureFormat, rune_gpu::RenderPipeline>,
}

impl GlobeEngine {
    fn new(device: &rune_gpu::Device) -> Self {
        rune::gpu::register_wgsl_compiler();
        let shader = device.create_shader_module(rune_gpu::ShaderModuleDescriptor {
            label: Some("save-land-globe-wgsl"),
            source: rune_gpu::ShaderSource::Wgsl(GLOBE_WGSL.into()),
        });
        let bgl = device.create_bind_group_layout(&rune_gpu::BindGroupLayoutDescriptor {
            label: Some("globe-uniform-bgl"),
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
        let uniforms = device.create_buffer(&rune_gpu::BufferDescriptor {
            label: Some("globe-uniforms"),
            size: std::mem::size_of::<GlobeUniforms>() as u64,
            usage: rune_gpu::BufferUsages::UNIFORM | rune_gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&rune_gpu::BindGroupDescriptor {
            label: Some("globe-uniform-bg"),
            layout: &bgl,
            entries: &[rune_gpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        let mut engine = Self {
            shader,
            bgl,
            uniforms,
            bind_group,
            pipelines: HashMap::new(),
        };
        for fmt in [
            rune_gpu::TextureFormat::Bgra8Unorm,
            rune_gpu::TextureFormat::Bgra8UnormSrgb,
            rune_gpu::TextureFormat::Rgba8Unorm,
            rune_gpu::TextureFormat::Rgba8UnormSrgb,
        ] {
            engine.pipeline_for(device, fmt);
        }
        engine
    }

    fn pipeline_for(
        &mut self,
        device: &rune_gpu::Device,
        format: rune_gpu::TextureFormat,
    ) -> &rune_gpu::RenderPipeline {
        let shader = &self.shader;
        let bgl = &self.bgl;
        self.pipelines.entry(format).or_insert_with(|| {
            let layout = device.create_pipeline_layout(&rune_gpu::PipelineLayoutDescriptor {
                label: Some("globe-pipeline-layout"),
                bind_group_layouts: &[Some(bgl)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&rune_gpu::RenderPipelineDescriptor {
                label: Some("globe-render-pipeline"),
                layout: Some(&layout),
                vertex: rune_gpu::VertexState {
                    module: shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(rune_gpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                primitive: rune_gpu::PrimitiveState {
                    topology: rune_gpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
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

fn deg_to_rad(deg: f64) -> f32 {
    (deg as f32) * (PI / 180.0)
}

/// Exact inverse of the WGSL ray-sphere camera projection: converts a click `(x, y)` inside a
/// viewport of size `(w, h)` into WGS84 `(lat_deg, lng_deg)` on the 3D Earth sphere.
pub fn screen_point_to_lat_lng(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    yaw: f32,
    pitch: f32,
    zoom: f32,
) -> Option<(f64, f64)> {
    if w <= 1.0 || h <= 1.0 {
        return None;
    }
    let u = (x / w).clamp(0.0, 1.0);
    let v = (y / h).clamp(0.0, 1.0);
    let aspect = w / h;
    let p_ndc_x = (u * 2.0 - 1.0) * aspect;
    let p_ndc_y = -(v * 2.0 - 1.0);

    let cam_dist = zoom.clamp(1.55, 3.6);
    let rd_raw = [p_ndc_x * 0.62, p_ndc_y * 0.62, -1.0_f32];
    let rd_len = (rd_raw[0] * rd_raw[0] + rd_raw[1] * rd_raw[1] + rd_raw[2] * rd_raw[2]).sqrt();
    let rd = [rd_raw[0] / rd_len, rd_raw[1] / rd_len, rd_raw[2] / rd_len];

    // Ray origin is (0, 0, cam_dist)
    let b = cam_dist * rd[2];
    let c = cam_dist * cam_dist - 1.0;
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    let t_hit = -b - disc.sqrt();
    let hit_x = rd[0] * t_hit;
    let hit_y = rd[1] * t_hit;
    let hit_z = cam_dist + rd[2] * t_hit;

    let cp = pitch.clamp(-1.25, 1.25).cos();
    let sp = pitch.clamp(-1.25, 1.25).sin();
    let cy = yaw.cos();
    let sy = yaw.sin();

    let py = hit_y * cp - hit_z * sp;
    let pz = hit_y * sp + hit_z * cp;
    let wx = hit_x * cy + pz * sy;
    let wy = py;
    let wz = -hit_x * sy + pz * cy;
    let wlen = (wx * wx + wy * wy + wz * wz).sqrt().max(1e-6);

    let lat_deg = ((wy / wlen).clamp(-1.0, 1.0).asin() * (180.0 / PI)) as f64;
    let lng_deg = ((wz / wlen).atan2(wx / wlen) * (180.0 / PI)) as f64;
    Some((lat_deg, lng_deg))
}

impl Compositor<crate::AppState> for GlobeCompositor {
    fn render(&mut self, f: &mut Frame<'_, crate::AppState>) {
        if self.key != Some(f.device_key()) {
            self.key = Some(f.device_key());
            self.engine = Some(GlobeEngine::new(f.device));
        }
        let Some(engine) = self.engine.as_mut() else {
            return f.draw_ui();
        };

        self.time += f.dt as f32;
        let state = &f.rt.state;
        let mut gpu_markers = [[0.0f32; 4]; MAX_GPU_MARKERS];
        let count = state.snapshot.markers.len().min(MAX_GPU_MARKERS);
        for (slot, marker) in gpu_markers.iter_mut().zip(state.snapshot.markers.iter().take(count))
        {
            *slot = [
                deg_to_rad(marker.lat),
                deg_to_rad(marker.lng),
                marker.kind,
                marker.intensity,
            ];
        }

        let auto_spin = if state.auto_rotate && !rune::is_headless() {
            self.time * 0.14
        } else {
            0.0
        };
        let yaw = state.yaw + auto_spin;
        let pitch = state.pitch;
        let zoom = state.zoom;
        let overshoot = state.snapshot.reality_result.overshoot_ratio as f32;
        let erosion_mult = state.snapshot.reality_result.erosion_multiplier as f32;
        let sel_lat = deg_to_rad(state.selected_lat);
        let sel_lng = deg_to_rad(state.selected_lng);
        let time = self.time;

        let (device, queue, clear) = (f.device, f.queue, f.rt.clear_color());
        f.prepare_ui();
        f.ui.draw_with(f.encoder, f.target, clear, &mut |pass, site| {
            if site.mark != GLOBE_SLOT {
                return;
            }
            let [x, y, w, h] = site.instance.rect;
            let uniforms = GlobeUniforms {
                rect: [x - site.origin[0], y - site.origin[1], w, h],
                viewport_time: [
                    site.size[0] as f32,
                    site.size[1] as f32,
                    if site.srgb_blend { 1.0 } else { 0.0 },
                    time,
                ],
                camera_reality: [yaw, pitch, zoom, overshoot],
                selection: [erosion_mult, sel_lat, sel_lng, count as f32],
                markers: gpu_markers,
            };
            queue.write_buffer(&engine.uniforms, 0, bytemuck::bytes_of(&uniforms));
            pass.set_pipeline(engine.pipeline_for(device, site.format));
            pass.set_bind_group(0, &engine.bind_group, &[]);
            pass.draw(0..4, 0..1);
        });
    }

    fn release_gpu(&mut self) {
        self.engine = None;
        self.key = None;
    }

    fn animating(&self) -> bool {
        // Only continuously animate when interactive; headless `--snap` frames settle immediately!
        !rune::is_headless()
    }
}
