//! Lightweight real-world elevation loader & persistent disk cache.
//!
//! Uses free public AWS Open Data Terrarium PNG tiles (`z=11`, ~35-60 KB ONCE per watershed,
//! cached forever in the OS cache dir — zero satellite imagery streaming, zero API keys).
//! Decodes PNG natively via `rune-codecs` (pure Rust, zero extra dependencies).
//! Provides biome-authentic deterministic terrain fallbacks when offline or in headless snaps.

use std::f64::consts::PI;
use std::path::{Path, PathBuf};

use rune_codecs::DecodeLimits;

pub const DEM_GRID_SIZE: usize = 17; // 17x17 sample grid covering the 37-hex sanctuary diorama
pub const TERRARIUM_ZOOM: u32 = 11;

#[derive(Clone, Debug)]
pub struct LocalDemGrid {
    pub center_lat: f64,
    pub center_lng: f64,
    pub biome_code: u8,
    pub elevations_m: Vec<f32>, // DEM_GRID_SIZE * DEM_GRID_SIZE
    pub min_m: f32,
    pub max_m: f32,
    pub source: String,
    pub is_live_dem: bool,
}

impl LocalDemGrid {
    /// Bilinearly samples elevation in meters across normalized diorama coords `u, v ∈ [0, 1]`.
    pub fn sample_norm(&self, u: f32, v: f32) -> f32 {
        let max_i = (DEM_GRID_SIZE - 1) as f32;
        let fx = (u.clamp(0.0, 1.0)) * max_i;
        let fy = (v.clamp(0.0, 1.0)) * max_i;
        let x0 = fx.floor() as usize;
        let y0 = fy.floor() as usize;
        let x1 = (x0 + 1).min(DEM_GRID_SIZE - 1);
        let y1 = (y0 + 1).min(DEM_GRID_SIZE - 1);
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;

        let e00 = self.elevations_m[y0 * DEM_GRID_SIZE + x0];
        let e10 = self.elevations_m[y0 * DEM_GRID_SIZE + x1];
        let e01 = self.elevations_m[y1 * DEM_GRID_SIZE + x0];
        let e11 = self.elevations_m[y1 * DEM_GRID_SIZE + x1];
        let top = e00 + (e10 - e00) * tx;
        let bot = e01 + (e11 - e01) * tx;
        top + (bot - top) * ty
    }

    /// Maps a local hex coordinate `(x, z)` in diorama units (`-3.8..=3.8`) into sculpted 3D height.
    pub fn sample_diorama_y(&self, x: f32, z: f32) -> f32 {
        let u = (x / 7.8 + 0.5).clamp(0.0, 1.0);
        let v = (z / 7.8 + 0.5).clamp(0.0, 1.0);
        let raw = self.sample_norm(u, v);
        let span = (self.max_m - self.min_m).max(12.0);
        let norm = ((raw - self.min_m) / span).clamp(0.0, 1.0);
        // Coastal mangroves stay low and tidal; alpine/montane ridges sculpt dramatic terraces.
        let relief_scale = match self.biome_code {
            1 => 0.52,
            0 => 0.85,
            5 => 0.72,
            6 => 1.85,
            _ => 1.25,
        };
        0.16 + norm * relief_scale
    }
}

pub fn lat_lng_to_tile(lat: f64, lng: f64, z: u32) -> (u32, u32, f32, f32) {
    let n = (1u32 << z) as f64;
    let clamped_lat = lat.clamp(-85.0511, 85.0511);
    let lat_rad = clamped_lat * (PI / 180.0);
    let fx = ((lng + 180.0) / 360.0) * n;
    let fy = (1.0 - ((lat_rad.tan() + 1.0 / lat_rad.cos()).ln() / PI)) * 0.5 * n;
    let tx = (fx.floor() as i64).rem_euclid(1i64 << z) as u32;
    let ty = (fy.floor() as i64).clamp(0, (1i64 << z) - 1) as u32;
    let sub_u = (fx - fx.floor()) as f32;
    let sub_v = (fy - fy.floor()) as f32;
    (tx, ty, sub_u, sub_v)
}

fn hash2(a: f64, b: f64) -> f64 {
    ((a * 12.9898 + b * 78.233).sin() * 43_758.5453)
        .abs()
        .fract()
}

/// Instant, deterministic, biome-authentic elevation grid matching real-world topography character
/// (flat tidal Mekong channels, terraced Kyoto/Nairobi hills, gentle Amazon basin river, coastal Lisbon cliffs).
pub fn fallback_dem_for(lat: f64, lng: f64, base_elev_m: i32, biome_code: u8) -> LocalDemGrid {
    let mut elevations = Vec::with_capacity(DEM_GRID_SIZE * DEM_GRID_SIZE);
    let mut min_m = f32::INFINITY;
    let mut max_m = f32::NEG_INFINITY;
    let phase = hash2(lat, lng) * std::f64::consts::TAU;

    for gy in 0..DEM_GRID_SIZE {
        let v = gy as f64 / (DEM_GRID_SIZE - 1) as f64 - 0.5;
        for gx in 0..DEM_GRID_SIZE {
            let u = gx as f64 / (DEM_GRID_SIZE - 1) as f64 - 0.5;
            let dist = (u * u + v * v).sqrt();
            let ridge = ((u * 5.1 + phase).sin() * (v * 4.7 - phase * 0.6).cos()) * 0.5 + 0.5;
            let fine = ((u * 10.3 - v * 7.9 + phase).sin()) * 0.25 + 0.25;
            let channel = ((v * 3.8 + (u * 5.0 + phase).sin() * 0.55).abs()).min(1.0);

            let e = match biome_code {
                // Coastal Mangrove (Mekong Delta): low flat islands carved by winding tidal channels!
                1 => {
                    let island = (channel * 1.35 - 0.18).max(0.0);
                    (base_elev_m as f64) * 0.1 + island * 9.0 + fine * 3.5 - 1.5
                }
                // Tropical Rainforest (Amazon Basin): gentle floodplain with river valley
                0 => (base_elev_m as f64) + channel * 28.0 + ridge * 18.0 + fine * 6.0,
                // Mediterranean (Lisbon): rolling sunlit coastal hills dropping to bay on one side
                2 => (base_elev_m as f64) + (u + 0.65).max(0.0) * 85.0 + ridge * 46.0 + fine * 10.0,
                // Temperate Broadleaf (Cascadia): forested ridge & creek hollow
                3 => (base_elev_m as f64) + channel * 72.0 + ridge * 55.0 + fine * 12.0,
                // Boreal Conifer (Laurentian): rolling shield lakes & granite rises
                4 => (base_elev_m as f64) + (dist * 45.0) + ridge * 42.0 + fine * 10.0,
                // Dryland Savanna: broad plateau with gentle dry wadi depression
                5 => (base_elev_m as f64) + channel * 24.0 + ridge * 22.0 + fine * 5.0,
                // Alpine Montane (Nairobi/Alps/Kyoto highlands): dramatic terraced mountain peaks
                _ => (base_elev_m as f64) + (1.0 - dist * 0.85).max(0.0) * 240.0 + ridge * 145.0 + fine * 28.0,
            };
            let ef = e as f32;
            min_m = min_m.min(ef);
            max_m = max_m.max(ef);
            elevations.push(ef);
        }
    }

    LocalDemGrid {
        center_lat: lat,
        center_lng: lng,
        biome_code,
        elevations_m: elevations,
        min_m,
        max_m,
        source: "Local Biome Relief (Offline Ready)".to_string(),
        is_live_dem: false,
    }
}

fn tile_cache_path(tx: u32, ty: u32) -> Option<PathBuf> {
    Some(
        rune::dirs::AppDirs::new("save-land-3d")?
            .cache()
            .join("tiles")
            .join(format!("terrarium_{TERRARIUM_ZOOM}_{tx}_{ty}.png")),
    )
}

fn decode_terrarium_patch(
    png_bytes: &[u8],
    lat: f64,
    lng: f64,
    sub_u: f32,
    sub_v: f32,
    biome_code: u8,
) -> Result<LocalDemGrid, String> {
    let decoded = rune_codecs::png::decode_rgba8(png_bytes, DecodeLimits::default())
        .map_err(|e| format!("Decode Terrarium PNG: {e:?}"))?;
    let w = decoded.info.width as usize;
    let h = decoded.info.height as usize;
    if w < 16 || h < 16 {
        return Err("Terrarium tile unexpectedly small".to_string());
    }

    // Sample a ~4.5 km window (approx ±0.14 of a z=11 tile) centered on the player's real coordinate.
    let half_span = 0.16_f32;
    let u_center = sub_u.clamp(half_span, 1.0 - half_span);
    let v_center = sub_v.clamp(half_span, 1.0 - half_span);

    let mut elevations = Vec::with_capacity(DEM_GRID_SIZE * DEM_GRID_SIZE);
    let mut min_m = f32::INFINITY;
    let mut max_m = f32::NEG_INFINITY;
    for gy in 0..DEM_GRID_SIZE {
        let fv = v_center + (gy as f32 / (DEM_GRID_SIZE - 1) as f32 - 0.5) * 2.0 * half_span;
        let py = ((fv * (h - 1) as f32).round() as usize).min(h - 1);
        for gx in 0..DEM_GRID_SIZE {
            let fu = u_center + (gx as f32 / (DEM_GRID_SIZE - 1) as f32 - 0.5) * 2.0 * half_span;
            let px = ((fu * (w - 1) as f32).round() as usize).min(w - 1);
            let idx = (py * w + px) * 4;
            let r = decoded.pixels[idx] as f32;
            let g = decoded.pixels[idx + 1] as f32;
            let b = decoded.pixels[idx + 2] as f32;
            let elev_m = (r * 256.0 + g + b / 256.0) - 32_768.0;
            min_m = min_m.min(elev_m);
            max_m = max_m.max(elev_m);
            elevations.push(elev_m);
        }
    }

    Ok(LocalDemGrid {
        center_lat: lat,
        center_lng: lng,
        biome_code,
        elevations_m: elevations,
        min_m,
        max_m,
        source: format!("Real Elevation DEM · AWS Terrarium z={TERRARIUM_ZOOM}"),
        is_live_dem: true,
    })
}

fn load_cached_tile_bytes(path: &Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    (bytes.len() > 256).then_some(bytes)
}

/// Checks persistent disk cache first; if absent, downloads the single ~40 KB AWS Terrarium z=11
/// DEM PNG ONCE and caches it forever. Falls back cleanly to biome relief on network error.
#[cfg(not(target_arch = "wasm32"))]
pub fn fetch_or_load_dem(lat: f64, lng: f64, base_elev_m: i32, biome_code: u8) -> LocalDemGrid {
    let (tx, ty, sub_u, sub_v) = lat_lng_to_tile(lat, lng, TERRARIUM_ZOOM);
    let cache_path = tile_cache_path(tx, ty);

    if let Some(ref p) = cache_path
        && let Some(bytes) = load_cached_tile_bytes(p)
        && let Ok(grid) = decode_terrarium_patch(&bytes, lat, lng, sub_u, sub_v, biome_code)
    {
        return LocalDemGrid {
            source: format!("Cached Real DEM · z={TERRARIUM_ZOOM} ({tx},{ty})"),
            ..grid
        };
    }

    let url = format!(
        "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{TERRARIUM_ZOOM}/{tx}/{ty}.png"
    );
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(6)))
        .build()
        .new_agent();

    if let Ok(mut resp) = agent
        .get(&url)
        .header("User-Agent", "save-land-3d/0.2 (+https://save.land)")
        .call()
        && let Ok(bytes) = resp.body_mut().read_to_vec()
        && bytes.len() > 256
        && let Ok(grid) = decode_terrarium_patch(&bytes, lat, lng, sub_u, sub_v, biome_code)
    {
        if let Some(ref p) = cache_path {
            if let Some(parent) = p.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(p, &bytes);
        }
        return grid;
    }

    fallback_dem_for(lat, lng, base_elev_m, biome_code)
}

#[cfg(target_arch = "wasm32")]
pub fn fetch_or_load_dem(lat: f64, lng: f64, base_elev_m: i32, biome_code: u8) -> LocalDemGrid {
    fallback_dem_for(lat, lng, base_elev_m, biome_code)
}
