//! Save Land 3D — Pure Blood `0.0.27` Core + Rune (`wgpu`) Cross-Platform Living Biosphere.
//!
//! Editorial, low-carbon 3D Earth (real Natural Earth 50m coastlines, rivers, lakes, country
//! borders & AWS Terrarium elevation — zero heavy satellite streaming!):
//!   - **Orbital Globe Mode:** Displaced 144x72 WGS84 sphere, logarithmic zoom (`1.56..=3.60`),
//!     city search (240 offline cities + live `save.land/api/globe/search`), 3D pine beacons & wildfires.
//!   - **Sanctuary Diorama Mode:** 37-hex sculpted real-elevation terrain cluster (`z=11` cached
//!     Terrarium DEM), shimmering tidal channels, wooden wildlife corridor bridges, 7 biome-specific
//!     low-poly 3D tree species with wind sway, solar acoustic guard pods, and wildfire fronts.

mod api;
mod blood_ffi;
mod cache;
mod globe_gfx;
mod mesh_gen;
mod terrain;
mod world_cities;

use api::{ActionOutcome, DEFAULT_API_BASE, InventorySlot, PairedGuardian, SearchPlace, SyncSnapshot};
use blood_ffi::HarvestInputC;
use cache::CachedSession;
use mesh_gen::{DioramaMesh, HexKind};
use rune::tok::{TextStyle, radius, type_};
use rune::{
    App, AppSpec, Color, Cursor, Cx, El, Latest, Phase, ScrollSpec, TextEdit, Tx, col, el, row,
    text, text_input,
};
use terrain::LocalDemGrid;

const CAPTION: TextStyle = TextStyle::new(11.0, 450.0);

// Editorial Biosphere Palette (crisp, airy, OLED-friendly earth tones)
const BG_VOID: Color = Color { r: 0.039, g: 0.063, b: 0.075, a: 1.0 };
const BG_PANEL: Color = Color { r: 0.063, g: 0.098, b: 0.114, a: 1.0 };
const BG_CARD: Color = Color { r: 0.086, g: 0.133, b: 0.153, a: 1.0 };
const BG_CHIP: Color = Color { r: 0.114, g: 0.173, b: 0.196, a: 1.0 };
const BORDER_SUBTLE: Color = Color { r: 0.180, g: 0.265, b: 0.288, a: 1.0 };
const INK_PRIMARY: Color = Color { r: 0.935, g: 0.962, b: 0.950, a: 1.0 };
const INK_MUTED: Color = Color { r: 0.640, g: 0.738, b: 0.725, a: 1.0 };
const EMERALD: Color = Color { r: 0.200, g: 0.820, b: 0.560, a: 1.0 };
const EMERALD_DIM: Color = Color { r: 0.086, g: 0.285, b: 0.212, a: 1.0 };
const AMBER: Color = Color { r: 0.945, g: 0.655, b: 0.200, a: 1.0 };
const AMBER_DIM: Color = Color { r: 0.300, g: 0.195, b: 0.065, a: 1.0 };
const CRIMSON: Color = Color { r: 0.950, g: 0.310, b: 0.220, a: 1.0 };
const CRIMSON_DIM: Color = Color { r: 0.320, g: 0.090, b: 0.075, a: 1.0 };
const SKY: Color = Color { r: 0.380, g: 0.760, b: 0.920, a: 1.0 };

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ScenarioMode {
    Harmony,
    Surge,
    Redline,
    Healed,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewMode {
    Orbital,
    Diorama,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectedTarget {
    Marker(usize),
    Unclaimed { lat_e4: i32, lng_e4: i32 },
}

enum BgUpdate {
    Sync(Result<SyncSnapshot, String>),
    Pair(Result<(PairedGuardian, Vec<InventorySlot>), String>),
    Action(Result<ActionOutcome, String>),
    Dem(LocalDemGrid),
    Search(Result<Vec<SearchPlace>, String>),
}

pub struct AppState {
    pub snapshot: SyncSnapshot,
    pub view_mode: ViewMode,
    // Orbital camera state (centered directly over real WGS84 coordinates!)
    pub cam_lat: f64,
    pub cam_lng: f64,
    pub zoom: f32,
    pub auto_rotate: bool,
    // Diorama camera state (37-hex local real-elevation sanctuary)
    pub diorama_yaw: f32,
    pub diorama_pitch: f32,
    pub diorama_dist: f32,
    pub dem: LocalDemGrid,
    pub diorama: DioramaMesh,
    pub selected_hex_idx: usize,
    pub markers_version: u64,
    pub diorama_version: u64,

    drag_start: [f64; 2],
    pub target: SelectedTarget,
    pub selected_lat: f64,
    pub selected_lng: f64,
    pub selected_elev_m: i32,
    pub selected_label: String,
    pub selected_subtitle: String,
    pub owned_parcels_sim: u64,
    pub scenario: ScenarioMode,
    pub search_input: TextEdit,
    pub search_results: Vec<SearchPlace>,
    pub pair_input: TextEdit,
    pub paired: Option<PairedGuardian>,
    pub inventory: Vec<InventorySlot>,
    pub status_banner: String,
    pub busy: bool,
    #[cfg(not(target_arch = "wasm32"))]
    bg: Latest<BgUpdate>,
}

fn angular_dist_deg(lat1: f64, lng1: f64, lat2: f64, lng2: f64) -> f64 {
    let dlat = lat1 - lat2;
    let mut dlng = (lng1 - lng2).abs();
    if dlng > 180.0 {
        dlng = 360.0 - dlng;
    }
    (dlat * dlat + dlng * dlng).sqrt()
}

fn estimate_elevation_m(lat: f64, lng: f64) -> i32 {
    let h = ((lat * 12.9898 + lng * 78.233).sin() * 43_758.5453)
        .abs()
        .fract();
    (15.0 + h * 420.0).round() as i32
}

impl AppState {
    fn new() -> Self {
        let mut state = Self::new_clean();
        if !rune::is_headless()
            && let Some(path) = cache::default_cache_path()
            && let Some(cached) = cache::load_session_from(&path)
        {
            if let Some(g) = cached.guardian {
                state.status_banner = format!(
                    "Restored Guardian {} ({} pts) · Real Natural Earth 50m loaded offline",
                    g.handle, g.eco_points
                );
                state.paired = Some(g);
            }
            if !cached.inventory.is_empty() {
                state.inventory = cached.inventory;
            }
        }
        state
    }

    fn new_clean() -> Self {
        let snapshot = api::default_offline_snapshot();
        let first = snapshot.markers[0].clone();
        let biome = blood_ffi::classify_biome(first.lat, first.lng, first.elevation_m);
        let dem = terrain::fallback_dem_for(first.lat, first.lng, first.elevation_m, biome);
        let diorama = mesh_gen::build_diorama_scene(&dem, false, 0.0);
        let center_idx = diorama
            .hexes
            .iter()
            .position(|h| h.q == 0 && h.r == 0)
            .unwrap_or(0);

        Self {
            snapshot,
            view_mode: ViewMode::Orbital,
            cam_lat: 16.0,
            cam_lng: 104.0,
            zoom: 2.55,
            auto_rotate: true,
            diorama_yaw: 0.54,
            diorama_pitch: 0.62,
            diorama_dist: 15.6,
            dem,
            diorama,
            selected_hex_idx: center_idx,
            markers_version: 1,
            diorama_version: 1,
            drag_start: [16.0, 104.0],
            target: SelectedTarget::Marker(0),
            selected_lat: first.lat,
            selected_lng: first.lng,
            selected_elev_m: first.elevation_m,
            selected_label: first.label,
            selected_subtitle: first.subtitle,
            owned_parcels_sim: 1,
            scenario: ScenarioMode::Harmony,
            search_input: TextEdit::new(""),
            search_results: Vec::new(),
            pair_input: TextEdit::new(""),
            paired: None,
            inventory: Vec::new(),
            status_banner:
                "Natural Earth 50m + Terrarium Relief ready · Zoom in or click Enter Sanctuary"
                    .to_string(),
            busy: false,
            #[cfg(not(target_arch = "wasm32"))]
            bg: Latest::default(),
        }
    }

    pub fn is_diorama_mode(&self) -> bool {
        self.view_mode == ViewMode::Diorama
    }

    fn selected_marker(&self) -> Option<&api::GlobeMarker> {
        match self.target {
            SelectedTarget::Marker(idx) => self.snapshot.markers.get(idx),
            SelectedTarget::Unclaimed { .. } => None,
        }
    }

    fn rebuild_diorama(&mut self, fetch_real_dem: bool) {
        let biome = blood_ffi::classify_biome(
            self.selected_lat,
            self.selected_lng,
            self.selected_elev_m,
        );
        let is_fire = self.selected_marker().is_some_and(|m| m.kind > 1.5);
        self.dem = terrain::fallback_dem_for(
            self.selected_lat,
            self.selected_lng,
            self.selected_elev_m,
            biome,
        );
        self.diorama = mesh_gen::build_diorama_scene(
            &self.dem,
            is_fire,
            self.snapshot.reality_result.overshoot_ratio as f32,
        );
        self.selected_hex_idx = self
            .diorama
            .hexes
            .iter()
            .position(|h| h.q == 0 && h.r == 0)
            .unwrap_or(0);
        self.diorama_version = self.diorama_version.wrapping_add(1);

        #[cfg(not(target_arch = "wasm32"))]
        if fetch_real_dem && !rune::is_headless() {
            let (lat, lng, elev) = (self.selected_lat, self.selected_lng, self.selected_elev_m);
            self.bg.request((lat, lng, elev, biome), |(la, ln, el, b)| {
                BgUpdate::Dem(terrain::fetch_or_load_dem(la, ln, el, b))
            });
        }
    }

    fn enter_diorama(&mut self) {
        self.view_mode = ViewMode::Diorama;
        self.auto_rotate = false;
        self.rebuild_diorama(true);
        self.status_banner = format!(
            "Entered 3D Sanctuary: {} · {} (click any hex or zoom out for globe)",
            self.selected_label, self.dem.source
        );
    }

    fn return_to_orbital(&mut self) {
        self.view_mode = ViewMode::Orbital;
        self.cam_lat = self.selected_lat.clamp(-78.0, 78.0);
        self.cam_lng = self.selected_lng;
        self.zoom = self.zoom.max(1.85);
        self.status_banner = format!("Orbital Atlas view · Focused on {}", self.selected_label);
    }

    fn adjust_zoom(&mut self, zoom_in: bool) {
        if self.view_mode == ViewMode::Orbital {
            let factor = if zoom_in { 0.80 } else { 1.25 };
            let next = self.zoom * factor;
            if next < 1.56 {
                self.enter_diorama();
            } else {
                self.zoom = next.clamp(1.56, 3.60);
            }
        } else {
            let factor = if zoom_in { 0.84 } else { 1.20 };
            let next = self.diorama_dist * factor;
            if next > 18.8 {
                self.return_to_orbital();
            } else {
                self.diorama_dist = next.clamp(4.8, 19.2);
            }
        }
    }

    fn focus_marker(&mut self, idx: usize) {
        if let Some(m) = self.snapshot.markers.get(idx).cloned() {
            self.target = SelectedTarget::Marker(idx);
            self.selected_lat = m.lat;
            self.selected_lng = m.lng;
            self.selected_elev_m = m.elevation_m;
            self.selected_label = m.label;
            self.selected_subtitle = m.subtitle;
            self.cam_lat = m.lat.clamp(-78.0, 78.0);
            self.cam_lng = m.lng;
            self.auto_rotate = false;
            self.markers_version = self.markers_version.wrapping_add(1);
            if self.view_mode == ViewMode::Diorama {
                self.rebuild_diorama(true);
            }
        }
    }

    fn jump_to_place(&mut self, name: String, lat: f64, lng: f64) {
        let clamped_lat = lat.clamp(-82.0, 82.0);
        let elev = estimate_elevation_m(clamped_lat, lng);
        let biome = blood_ffi::classify_biome(clamped_lat, lng, elev);
        self.target = SelectedTarget::Unclaimed {
            lat_e4: (clamped_lat * 10_000.0).round() as i32,
            lng_e4: (lng * 10_000.0).round() as i32,
        };
        self.selected_lat = clamped_lat;
        self.selected_lng = lng;
        self.selected_elev_m = elev;
        self.selected_label = name.clone();
        self.selected_subtitle = format!("Real Location · {}", blood_ffi::biome_label(biome));
        self.cam_lat = clamped_lat.clamp(-78.0, 78.0);
        self.cam_lng = lng;
        self.zoom = self.zoom.min(1.68).max(1.56);
        self.auto_rotate = false;
        self.markers_version = self.markers_version.wrapping_add(1);
        self.status_banner = format!(
            "Flew to {name} ({clamped_lat:.2}°, {lng:.2}°) — click Enter Sanctuary for 3D trees!"
        );
        if self.view_mode == ViewMode::Diorama {
            self.rebuild_diorama(true);
        }
    }

    fn pick_globe_coordinate(&mut self, lat: f64, lng: f64) {
        let mut best: Option<(usize, f64)> = None;
        for (idx, m) in self.snapshot.markers.iter().enumerate() {
            let d = angular_dist_deg(lat, lng, m.lat, m.lng);
            let snap_deg = (self.zoom as f64 * 2.4).clamp(2.5, 6.5);
            if d <= snap_deg && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((idx, d));
            }
        }
        if let Some((idx, _)) = best {
            self.focus_marker(idx);
            self.status_banner = format!(
                "Selected {} — click Enter Sanctuary to explore in 3D!",
                self.selected_label
            );
            return;
        }

        let clamped_lat = lat.clamp(-82.0, 82.0);
        let elev = estimate_elevation_m(clamped_lat, lng);
        let biome = blood_ffi::classify_biome(clamped_lat, lng, elev);
        let ns = if clamped_lat >= 0.0 { "N" } else { "S" };
        let ew = if lng >= 0.0 { "E" } else { "W" };

        self.target = SelectedTarget::Unclaimed {
            lat_e4: (clamped_lat * 10_000.0).round() as i32,
            lng_e4: (lng * 10_000.0).round() as i32,
        };
        self.selected_lat = clamped_lat;
        self.selected_lng = lng;
        self.selected_elev_m = elev;
        self.selected_label = format!(
            "Parcel ({:.2}°{}, {:.2}°{})",
            clamped_lat.abs(),
            ns,
            lng.abs(),
            ew
        );
        self.selected_subtitle = format!("First-Mover H3 · {}", blood_ffi::biome_label(biome));
        self.markers_version = self.markers_version.wrapping_add(1);
        self.status_banner = format!(
            "Targeted {} at ({clamped_lat:.2}°, {lng:.2}°) — Claim or Enter Sanctuary!",
            blood_ffi::biome_label(biome)
        );
    }

    fn pick_diorama_hex_at(&mut self, idx: usize) {
        if let Some(hex) = self.diorama.hexes.get(idx).cloned() {
            self.selected_hex_idx = idx;
            self.selected_lat = hex.lat;
            self.selected_lng = hex.lng;
            self.selected_elev_m = hex.elev_m;
            let role = match hex.kind {
                HexKind::Water => "Tidal Channel / Watershed",
                HexKind::ForestOwner => "Primary Sanctuary (Tier 3)",
                HexKind::ForestNeighbor => "Connected Neighbor Corridor",
                HexKind::UnclaimedMeadow => "Open Restoration Hex",
                HexKind::WildfireFront => "Active Wildfire Front",
            };
            self.selected_label = format!("Hex ({}, {}) · {}m", hex.q, hex.r, hex.elev_m);
            self.selected_subtitle = role.to_string();
            self.status_banner = format!("Selected {role} ({:.3}°, {:.3}°)", hex.lat, hex.lng);
        }
    }

    fn inventory_qty(&self, key: &str) -> u64 {
        self.inventory
            .iter()
            .find(|s| s.key == key)
            .map(|s| s.qty)
            .unwrap_or(0)
    }

    fn apply_scenario(&mut self, mode: ScenarioMode) {
        self.scenario = mode;
        let mut inp = self.snapshot.reality_input;
        match mode {
            ScenarioMode::Harmony => {
                inp.wildfire_count = 18;
                inp.co2_ppm = 426.4;
                inp.community_trees_30d = 1200;
                inp.community_trees_all_time = 1200;
                inp.v_game_daily = 12.0;
                self.status_banner =
                    "Harmony: virtual growth within +20% of real Earth healing (1.0x)".to_string();
            }
            ScenarioMode::Surge => {
                inp.wildfire_count = 35;
                inp.co2_ppm = 430.0;
                inp.community_trees_30d = 150;
                inp.community_trees_all_time = 150;
                inp.v_game_daily = 28.0;
                self.status_banner =
                    "Deforestation Surge: virtual speed outpacing real reforestation!".to_string();
            }
            ScenarioMode::Redline => {
                inp.wildfire_count = 50;
                inp.co2_ppm = 432.0;
                inp.community_trees_30d = 0;
                inp.community_trees_all_time = 0;
                inp.v_game_daily = 46.0;
                self.status_banner =
                    "Planetary Redline (3.0x cap): exposed hexes ignite until real trees plant!"
                        .to_string();
            }
            ScenarioMode::Healed => {
                inp.wildfire_count = 50;
                inp.co2_ppm = 432.0;
                inp.community_trees_30d = 10_000;
                inp.community_trees_all_time = 10_000;
                inp.v_game_daily = 46.0;
                self.status_banner =
                    "+10,000 verified real-world trees lifted B_real back to Harmony!".to_string();
            }
        }
        self.snapshot.reality_input = inp;
        self.snapshot.reality_result = blood_ffi::compute_reality(inp);
        let is_fire = self.selected_marker().is_some_and(|m| m.kind > 1.5);
        self.diorama = mesh_gen::build_diorama_scene(
            &self.dem,
            is_fire,
            self.snapshot.reality_result.overshoot_ratio as f32,
        );
        self.diorama_version = self.diorama_version.wrapping_add(1);
    }

    fn trigger_city_search(&mut self) {
        let q = self.search_input.text.trim().to_string();
        if q.is_empty() {
            self.search_results.clear();
            return;
        }
        // Instant zero-network results from embedded Natural Earth 240-city atlas!
        let local: Vec<SearchPlace> = world_cities::search_offline(&q, 4)
            .into_iter()
            .map(|c| SearchPlace {
                name: format!("{}, {}", c.name, c.country),
                lat: c.lat,
                lng: c.lng,
            })
            .collect();
        if let Some(first) = local.first().cloned() {
            self.jump_to_place(first.name, first.lat, first.lng);
        }
        self.search_results = local;

        #[cfg(not(target_arch = "wasm32"))]
        if !rune::is_headless() {
            self.bg.request(q, |query| {
                BgUpdate::Search(api::search_places(DEFAULT_API_BASE, &query))
            });
        }
    }

    fn seed_gameplay_scene(&mut self) {
        self.paired = Some(PairedGuardian {
            guardian_id: "g_native_demo".to_string(),
            handle: "CanopyKeeper".to_string(),
            eco_points: 85,
            total_trees_planted: 14,
        });
        self.inventory = vec![
            InventorySlot { key: "heirloom_seeds".to_string(), label: "Heirloom Seeds".to_string(), qty: 4, crafted: false },
            InventorySlot { key: "biochar_carbon".to_string(), label: "Biochar".to_string(), qty: 3, crafted: false },
            InventorySlot { key: "wildflower_wax".to_string(), label: "Beeswax".to_string(), qty: 2, crafted: false },
            InventorySlot { key: "wildfire_seed_bombs".to_string(), label: "Seed Bombs".to_string(), qty: 1, crafted: true },
            InventorySlot { key: "solar_acoustic_pod".to_string(), label: "Acoustic Pod".to_string(), qty: 1, crafted: true },
        ];
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn persist_cache_async(&self) {
        if rune::is_headless() {
            return;
        }
        let Some(path) = cache::default_cache_path() else {
            return;
        };
        let session = CachedSession {
            guardian: self.paired.clone(),
            inventory: self.inventory.clone(),
            last_synced_label: Some(self.snapshot.source_label.clone()),
        };
        std::thread::spawn(move || {
            let _ = cache::save_session_to(&path, &session);
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn require_guardian_id(&mut self, action_name: &str) -> Option<String> {
        if let Some(g) = &self.paired {
            Some(g.guardian_id.clone())
        } else {
            self.status_banner = format!(
                "Pair your 6-char code from https://save.land/play before {action_name}."
            );
            None
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn trigger_live_sync(&mut self) {
        self.busy = true;
        self.status_banner = format!("Syncing live telemetry from {DEFAULT_API_BASE}…");
        self.bg.request(DEFAULT_API_BASE.to_string(), |url| {
            BgUpdate::Sync(api::fetch_live_snapshot(&url))
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn trigger_pair_redeem(&mut self) {
        let code = self.pair_input.text.trim().to_uppercase();
        if code.len() != 6 {
            self.status_banner =
                "Enter a 6-character code generated at https://save.land/play.".to_string();
            return;
        }
        self.busy = true;
        self.status_banner = format!("Pairing code {code} with {DEFAULT_API_BASE}…");
        self.bg.request(code, |c| {
            BgUpdate::Pair(api::redeem_pair_code(DEFAULT_API_BASE, &c))
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn trigger_claim_here(&mut self) {
        let Some(gid) = self.require_guardian_id("claiming a parcel") else { return };
        let (lat, lng) = (self.selected_lat, self.selected_lng);
        let biome = blood_ffi::classify_biome(lat, lng, self.selected_elev_m);
        let species = api::biome_species_wire_key(biome).to_string();
        let label = format!("{} Grove", blood_ffi::biome_label(biome));
        self.busy = true;
        self.status_banner = format!("Claiming ({lat:.2}°, {lng:.2}°) on {DEFAULT_API_BASE}…");
        self.bg.request((gid, lat, lng, species, label), |(gid, lat, lng, sp, lbl)| {
            BgUpdate::Action(api::claim_parcel(DEFAULT_API_BASE, &gid, lat, lng, &sp, &lbl))
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn trigger_tend_selected(&mut self) {
        let Some(gid) = self.require_guardian_id("tending a sanctuary") else { return };
        let Some(h3) = self.selected_marker().map(|m| m.h3_index.clone()).filter(|s| !s.is_empty()) else {
            self.status_banner = "Select a claimed forest parcel first.".to_string();
            return;
        };
        self.busy = true;
        self.bg.request((gid, h3), |(gid, h3)| {
            BgUpdate::Action(api::tend_parcel(DEFAULT_API_BASE, &gid, &h3))
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn trigger_support_selected(&mut self) {
        let Some(gid) = self.require_guardian_id("supporting a neighbor") else { return };
        let Some(h3) = self.selected_marker().map(|m| m.h3_index.clone()).filter(|s| !s.is_empty()) else {
            self.status_banner = "Select a neighbor forest corridor first.".to_string();
            return;
        };
        self.busy = true;
        self.bg.request((gid, h3), |(gid, h3)| {
            BgUpdate::Action(api::support_neighbor(DEFAULT_API_BASE, &gid, &h3))
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn trigger_harvest_selected(&mut self) {
        let Some(gid) = self.require_guardian_id("harvesting forest produces") else { return };
        let Some(h3) = self.selected_marker().map(|m| m.h3_index.clone()).filter(|s| !s.is_empty()) else {
            self.status_banner = "Select your claimed parcel to harvest.".to_string();
            return;
        };
        self.busy = true;
        self.bg.request((gid, h3), |(gid, h3)| {
            BgUpdate::Action(api::harvest_parcel(DEFAULT_API_BASE, &gid, &h3))
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn trigger_craft(&mut self, recipe_key: &'static str) {
        let Some(gid) = self.require_guardian_id("crafting ecological goods") else { return };
        self.busy = true;
        self.bg.request((gid, recipe_key), |(gid, key)| {
            BgUpdate::Action(api::craft_item(DEFAULT_API_BASE, &gid, key))
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn trigger_deploy_item(&mut self, item_key: &'static str, onto_wildfire: bool) {
        let Some(gid) = self.require_guardian_id("deploying crafted tools") else { return };
        let target_eonet = if onto_wildfire {
            self.selected_marker().map(|m| m.eonet_id.clone()).filter(|s| !s.is_empty())
        } else {
            None
        };
        let target_h3 = if !onto_wildfire {
            self.selected_marker().map(|m| m.h3_index.clone()).filter(|s| !s.is_empty())
        } else {
            None
        };
        if target_eonet.is_none() && target_h3.is_none() {
            self.status_banner = if onto_wildfire {
                "Select an active NASA Wildfire pin first.".to_string()
            } else {
                "Select a living forest parcel first.".to_string()
            };
            return;
        }
        self.busy = true;
        self.bg.request((gid, item_key, target_h3, target_eonet), |(gid, key, h3, eonet)| {
            BgUpdate::Action(api::deploy_crafted_item(DEFAULT_API_BASE, &gid, key, h3.as_deref(), eonet.as_deref()))
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn trigger_wildfire_relief(&mut self, points: u64) {
        let Some(gid) = self.require_guardian_id("sending wildfire relief") else { return };
        let Some(eonet_id) = self.selected_marker().map(|m| m.eonet_id.clone()).filter(|s| !s.is_empty()) else {
            self.status_banner = "Select an active NASA Wildfire pin first.".to_string();
            return;
        };
        self.busy = true;
        self.bg.request((gid, eonet_id, points), |(gid, eid, pts)| {
            BgUpdate::Action(api::send_wildfire_relief(DEFAULT_API_BASE, &gid, &eid, pts))
        });
    }
}

fn reality_palette(status_code: u8) -> (Color, Color, &'static str) {
    match status_code {
        0 => (EMERALD, EMERALD_DIM, "HARMONY"),
        1 => (AMBER, AMBER_DIM, "STRAIN"),
        2 => (AMBER, AMBER_DIM, "SURGE"),
        _ => (CRIMSON, CRIMSON_DIM, "REDLINE"),
    }
}

fn chip_button(
    key: &'static str,
    label: &str,
    active: bool,
    accent: Color,
    accent_bg: Color,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    let bg = if active { accent_bg } else { BG_CHIP };
    let border = if active { accent } else { BORDER_SUBTLE };
    let fg = if active { INK_PRIMARY } else { INK_MUTED };
    el().key(key)
        .role("button")
        .label(label)
        .px(9.0)
        .h(26.0)
        .center()
        .radius(radius::SM)
        .fill(bg)
        .border(1.0, border)
        .hover(if active { accent_bg } else { BORDER_SUBTLE })
        .focusable(true)
        .cursor(Cursor::Pointer)
        .on_press(on_press)
        .child(text(label).font(CAPTION).color(fg))
}

fn metric_tile(label: &str, value: String, value_color: Color) -> El {
    col().grow(1.0)
        .padding(7.0)
        .gap(2.0)
        .radius(radius::SM)
        .fill(BG_PANEL)
        .border(1.0, BORDER_SUBTLE)
        .child(text(label).font(CAPTION).color(INK_MUTED))
        .child(text(value).font(type_::LABEL.mono()).color(value_color))
}

fn view(s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let r = s.snapshot.reality_result;
    let (status_fg, status_bg, status_tag) = reality_palette(r.status_code);
    let is_diorama = s.is_diorama_mode();

    let biome_code = blood_ffi::classify_biome(s.selected_lat, s.selected_lng, s.selected_elev_m);
    let biome_name = blood_ffi::biome_label(biome_code);
    let native_species = blood_ffi::native_species_code_for_biome(biome_code);
    let claim_quote = blood_ffi::quote_claim(s.owned_parcels_sim, 1, r.expansion_multiplier);
    let erosion_lone = blood_ffi::compute_erosion(92, false, false, r.erosion_multiplier);
    let erosion_corr = blood_ffi::compute_erosion(92, true, false, r.erosion_multiplier);
    let tier_gate = blood_ffi::evaluate_tier(2, 120, 0, 0, 1, 0);
    let harvest = blood_ffi::compute_harvest(HarvestInputC {
        biome_code,
        species_code: native_species,
        weather_code: if r.status_code >= 2 { 4 } else { 1 },
        canopy_tier: 3,
        understory_code: 0,
        floor_code: 0,
        weather_growth_mult: if r.status_code >= 2 { 0.72 } else { 1.25 },
        corridor_neighbors: 2,
        health: 92,
        minutes_since_harvest: 360,
    });
    let seeds_qty = s.inventory_qty("heirloom_seeds");
    let biochar_qty = s.inventory_qty("biochar_carbon");
    let wax_qty = s.inventory_qty("wildflower_wax");
    let seed_bombs_qty = s.inventory_qty("wildfire_seed_bombs");
    let pods_qty = s.inventory_qty("solar_acoustic_pod");
    let compost_qty = s.inventory_qty("canopy_compost");
    let treasury = blood_ffi::split_treasury(s.snapshot.weekly_gross_atoms, 50, 5, false);

    let active_marker = s.selected_marker();
    let is_wildfire = if is_diorama {
        s.diorama
            .hexes
            .get(s.selected_hex_idx)
            .is_some_and(|h| h.kind == HexKind::WildfireFront)
    } else {
        active_marker.is_some_and(|m| m.kind > 1.5)
    };
    let is_owned_by_me = if is_diorama {
        s.diorama
            .hexes
            .get(s.selected_hex_idx)
            .is_some_and(|h| h.kind == HexKind::ForestOwner)
    } else {
        active_marker.is_some_and(|m| {
            m.kind < 1.5
                && s.paired
                    .as_ref()
                    .is_some_and(|g| !m.owner_id.is_empty() && m.owner_id == g.guardian_id)
        })
    };
    let is_neighbor_parcel = if is_diorama {
        s.diorama
            .hexes
            .get(s.selected_hex_idx)
            .is_some_and(|h| h.kind == HexKind::ForestNeighbor)
    } else {
        active_marker.is_some_and(|m| m.kind < 1.5 && !is_owned_by_me)
    };

    // Header Bar with City Search + Mode Switcher
    let header = row()
        .w_full()
        .h(50.0)
        .px(14.0)
        .items_center()
        .gap(8.0)
        .fill(BG_PANEL)
        .border(1.0, BORDER_SUBTLE)
        .child(
            row().items_center().gap(7.0)
                .child(el().size(10.0, 10.0).radius(5.0).fill(status_fg))
                .child(text("SAVE LAND 3D").font(type_::TITLE).color(INK_PRIMARY))
                .child(
                    el().px(7.0).h(21.0).center().radius(radius::SM)
                        .fill(EMERALD_DIM).border(1.0, EMERALD)
                        .child(text("Natural Earth 50m · Pure Blood").font(CAPTION).color(EMERALD)),
                ),
        )
        .child(
            text_input(&s.search_input, type_::LABEL)
                .key("city-search")
                .label("Search city or location")
                .placeholder("Search city (Hanoi, Tokyo, Manaus…)", INK_MUTED)
                .color(INK_PRIMARY)
                .w(245.0)
                .h(28.0)
                .px(9.0)
                .radius(radius::SM)
                .fill(BG_VOID)
                .border(1.0, BORDER_SUBTLE)
                .on_edit(|st: &mut AppState| &mut st.search_input)
                .on_submit(|st: &mut AppState, _| st.trigger_city_search()),
        )
        .child(chip_button("btn-search", "Go", false, SKY, BG_CHIP, |st| st.trigger_city_search()))
        .child(el().grow(1.0))
        .child(chip_button(
            "btn-mode-toggle",
            if is_diorama { "Back to Globe" } else { "Enter Sanctuary" },
            is_diorama,
            EMERALD,
            EMERALD_DIM,
            |st| {
                if st.is_diorama_mode() {
                    st.return_to_orbital();
                } else {
                    st.enter_diorama();
                }
            },
        ))
        .child(chip_button(
            "btn-sync-live",
            if s.busy { "Syncing…" } else { "Sync Live" },
            false,
            SKY,
            BG_CHIP,
            |st| {
                #[cfg(not(target_arch = "wasm32"))]
                st.trigger_live_sync();
            },
        ));

    // Left 3D Viewport (real Depth32Float Orbital Earth OR 37-Hex Low-Poly Sanctuary Diorama!)
    let altitude_label = if is_diorama {
        format!("SANCTUARY 3D · ~{:.0}m elev · {}m span", s.selected_elev_m, (s.diorama_dist * 420.0).round() as i32)
    } else {
        format!("ORBITAL ATLAS · {:.1}x zoom · {:.1}°, {:.1}°", (3.60 / s.zoom).max(1.0), s.cam_lat, s.cam_lng)
    };

    let mut viewport = el()
        .key("globe-viewport")
        .w_full()
        .grow(1.0)
        .fill(BG_VOID)
        .border(1.0, if r.status_code >= 3 { CRIMSON } else { BORDER_SUBTLE })
        .cursor(Cursor::Grab)
        .on_drag(|st: &mut AppState, d, _tx| match d.phase {
            Phase::Down => {
                if st.is_diorama_mode() {
                    st.drag_start = [st.diorama_yaw as f64, st.diorama_pitch as f64];
                } else {
                    st.drag_start = [st.cam_lat, st.cam_lng];
                }
                st.auto_rotate = false;
            }
            Phase::Move => {
                if d.dx.abs() >= 3.0 || d.dy.abs() >= 3.0 {
                    if st.is_diorama_mode() {
                        st.diorama_yaw = st.drag_start[0] as f32 - d.dx * 0.008;
                        st.diorama_pitch = (st.drag_start[1] as f32 + d.dy * 0.006).clamp(0.24, 1.24);
                    } else {
                        let scale = (st.zoom * 0.14) as f64;
                        st.cam_lng = st.drag_start[1] - (d.dx as f64) * scale;
                        st.cam_lat = (st.drag_start[0] + (d.dy as f64) * scale).clamp(-78.0, 78.0);
                    }
                }
            }
            Phase::Up => {
                if d.dx.abs() < 4.0 && d.dy.abs() < 4.0 {
                    if st.is_diorama_mode() {
                        if let Some(hex_idx) = globe_gfx::screen_point_to_hex(
                            d.x, d.y, d.w, d.h, st.diorama_yaw, st.diorama_pitch, st.diorama_dist, &st.diorama.hexes,
                        ) {
                            st.pick_diorama_hex_at(hex_idx);
                        }
                    } else if let Some((lat, lng)) = globe_gfx::screen_point_to_lat_lng(
                        d.x, d.y, d.w, d.h, st.cam_lat, st.cam_lng, st.zoom,
                    ) {
                        st.pick_globe_coordinate(lat, lng);
                    }
                }
            }
        })
        .on_wheel(|st: &mut AppState, ev, _tx| {
            // Smooth cross-platform scroll zoom: negative dy OR positive wheel delta moves seamlessly
            if ev.dy.abs() > 0.01 {
                st.adjust_zoom(ev.dy < 0.0);
            }
            true
        })
        .child(rune::effect(globe_gfx::GLOBE_SLOT).key("globe-canvas").w_full().h_full())
        .child(
            row()
                .absolute(12.0, 12.0)
                .px(11.0)
                .py(6.0)
                .gap(9.0)
                .items_center()
                .radius(radius::MD)
                .fill(status_bg)
                .border(1.0, status_fg)
                .child(el().size(8.0, 8.0).radius(4.0).fill(status_fg))
                .child(
                    text(format!(
                        "{status_tag} · Erosion {:.2}x · {altitude_label}",
                        r.erosion_multiplier
                    ))
                    .font(type_::LABEL.mono())
                    .color(INK_PRIMARY),
                ),
        )
        .child(
            row()
                .absolute(12.0, 48.0)
                .gap(5.0)
                .items_center()
                .child(chip_button("btn-zoom-in", "Zoom +", false, EMERALD, EMERALD_DIM, |st| st.adjust_zoom(true)))
                .child(chip_button("btn-zoom-out", "Zoom −", false, SKY, BG_CHIP, |st| st.adjust_zoom(false)))
                .child(
                    el().px(9.0).h(26.0).center().radius(radius::SM)
                        .fill(Color { r: 0.04, g: 0.07, b: 0.08, a: 0.78 })
                        .border(1.0, BORDER_SUBTLE)
                        .child(
                            text(if is_diorama {
                                "Click hex to inspect · Drag to orbit · Zoom out for Earth"
                            } else {
                                "Click land to target · Drag to spin · Zoom in for 3D trees"
                            })
                            .font(CAPTION)
                            .color(INK_MUTED),
                        ),
                ),
        );

    if !s.search_results.is_empty() {
        let mut results_strip = row().absolute(12.0, 82.0).gap(5.0).items_center();
        for (i, place) in s.search_results.iter().take(4).enumerate() {
            let p_clone = place.clone();
            let short = p_clone.name.split(',').next().unwrap_or(&p_clone.name).to_string();
            let key: &'static str = match i {
                0 => "sr-0",
                1 => "sr-1",
                2 => "sr-2",
                _ => "sr-3",
            };
            results_strip = results_strip.child(chip_button(key, &short, false, EMERALD, EMERALD_DIM, move |st| {
                st.jump_to_place(p_clone.name.clone(), p_clone.lat, p_clone.lng);
                st.search_results.clear();
            }));
        }
        viewport = viewport.child(results_strip);
    }

    // Quick-focus biome + NASA Wildfire Watch strip along bottom of viewport
    let mut focus_bar = row().w_full().gap(5.0).items_center();
    let presets: [(&'static str, &'static str, usize, bool); 7] = [
        ("focus-0", "HCMC", 0, false),
        ("focus-1", "Amazon", 1, false),
        ("focus-2", "Cascadia", 2, false),
        ("focus-3", "Lisbon", 3, false),
        ("focus-4", "Kyoto", 4, false),
        ("focus-5", "Nairobi", 5, false),
        ("focus-fire", "NASA Fire", 7, true),
    ];
    for (key, label, idx, fire_accent) in presets {
        let active = s.target == SelectedTarget::Marker(idx);
        let (acc, bg) = if fire_accent { (CRIMSON, CRIMSON_DIM) } else { (EMERALD, EMERALD_DIM) };
        focus_bar = focus_bar.child(chip_button(key, label, active, acc, bg, move |st| {
            st.focus_marker(idx);
        }));
    }

    let left_pane = col()
        .grow(1.58)
        .h_full()
        .gap(8.0)
        .child(viewport)
        .child(focus_bar)
        .child(
            row()
                .w_full()
                .px(10.0)
                .py(5.0)
                .radius(radius::SM)
                .fill(BG_PANEL)
                .border(1.0, BORDER_SUBTLE)
                .child(text(&s.status_banner).font(CAPTION).color(INK_MUTED)),
        );

    // Context-sensitive live Gameplay Action Row
    let action_row = if is_wildfire {
        let relief_label = format!(
            "Send Relief (5 pts · {}/{})",
            active_marker.map(|m| m.relief_points).unwrap_or(0),
            active_marker.map(|m| m.relief_target).unwrap_or(100)
        );
        let bomb_label = format!("Seed Bombs ({seed_bombs_qty})");
        row().w_full().gap(5.0)
            .child(chip_button("act-relief", &relief_label, true, CRIMSON, CRIMSON_DIM, |st| {
                #[cfg(not(target_arch = "wasm32"))]
                st.trigger_wildfire_relief(5);
            }))
            .child(chip_button("act-drop-bombs", &bomb_label, seed_bombs_qty > 0, AMBER, AMBER_DIM, |st| {
                #[cfg(not(target_arch = "wasm32"))]
                st.trigger_deploy_item("wildfire_seed_bombs", true);
            }))
    } else if is_owned_by_me {
        row().w_full().gap(5.0)
            .child(chip_button("act-tend", "Tend (+HP)", true, EMERALD, EMERALD_DIM, |st| {
                #[cfg(not(target_arch = "wasm32"))]
                st.trigger_tend_selected();
            }))
            .child(chip_button("act-harvest", "Harvest", true, SKY, BG_CHIP, |st| {
                #[cfg(not(target_arch = "wasm32"))]
                st.trigger_harvest_selected();
            }))
            .child(chip_button("act-compost", &format!("Compost ({compost_qty})"), compost_qty > 0, EMERALD, EMERALD_DIM, |st| {
                #[cfg(not(target_arch = "wasm32"))]
                st.trigger_deploy_item("canopy_compost", false);
            }))
    } else if is_neighbor_parcel {
        row().w_full().gap(5.0)
            .child(chip_button("act-support", "Support Neighbor (0 pts)", true, EMERALD, EMERALD_DIM, |st| {
                #[cfg(not(target_arch = "wasm32"))]
                st.trigger_support_selected();
            }))
            .child(chip_button("act-pod", &format!("Shield Pod ({pods_qty})"), pods_qty > 0, SKY, BG_CHIP, |st| {
                #[cfg(not(target_arch = "wasm32"))]
                st.trigger_deploy_item("solar_acoustic_pod", false);
            }))
    } else {
        let claim_label = format!(
            "Claim Here ({} pts · {})",
            claim_quote.tethered_cost_points,
            api::biome_species_wire_key(biome_code)
        );
        row().w_full().gap(5.0).child(chip_button("act-claim", &claim_label, true, EMERALD, EMERALD_DIM, |st| {
            #[cfg(not(target_arch = "wasm32"))]
            st.trigger_claim_here();
        }))
    };

    // Right Command Deck
    let reality_card = col()
        .w_full()
        .padding(10.0)
        .gap(7.0)
        .radius(radius::MD)
        .fill(BG_CARD)
        .border(1.0, status_fg)
        .child(
            row().w_full().items_center().gap(6.0)
                .child(text("THE REALITY TETHER").font(type_::LABEL).color(status_fg))
                .child(el().grow(1.0))
                .child(text(blood_ffi::reality_status_label(r.status_code)).font(CAPTION).color(INK_PRIMARY)),
        )
        .child(
            row().w_full().gap(5.0)
                .child(metric_tile("B_real / d", format!("{:.2}", r.b_real_daily), EMERALD))
                .child(metric_tile("Allowed (+20%)", format!("{:.2}", r.allowed_daily_rate), SKY))
                .child(metric_tile("Erosion / Claim", format!("{:.1}x / {:.1}x", r.erosion_multiplier, r.expansion_multiplier), status_fg)),
        )
        .child(
            row().w_full().gap(5.0)
                .child(chip_button("sc-harmony", "Harmony", s.scenario == ScenarioMode::Harmony, EMERALD, EMERALD_DIM, |st| st.apply_scenario(ScenarioMode::Harmony)))
                .child(chip_button("sc-surge", "Surge", s.scenario == ScenarioMode::Surge, AMBER, AMBER_DIM, |st| st.apply_scenario(ScenarioMode::Surge)))
                .child(chip_button("sc-redline", "Redline", s.scenario == ScenarioMode::Redline, CRIMSON, CRIMSON_DIM, |st| st.apply_scenario(ScenarioMode::Redline)))
                .child(chip_button("sc-healed", "+10k Trees", s.scenario == ScenarioMode::Healed, EMERALD, EMERALD_DIM, |st| st.apply_scenario(ScenarioMode::Healed))),
        );

    let inspector_card = col()
        .w_full()
        .padding(10.0)
        .gap(7.0)
        .radius(radius::MD)
        .fill(BG_CARD)
        .border(1.0, if is_wildfire { CRIMSON } else { BORDER_SUBTLE })
        .child(
            row().w_full().items_center().gap(6.0)
                .child(text(&s.selected_label).font(type_::LABEL).color(INK_PRIMARY))
                .child(el().grow(1.0))
                .child(text(format!("{:.2}°, {:.2}°", s.selected_lat, s.selected_lng)).font(CAPTION.mono()).color(INK_MUTED)),
        )
        .child(
            text(format!("{} · {}", biome_name, s.selected_subtitle))
                .w_full()
                .font(CAPTION)
                .color(if is_wildfire { AMBER } else { EMERALD }),
        )
        .child(action_row)
        .child(
            row().w_full().gap(5.0)
                .child(metric_tile("Exp Claim Cost", format!("{} pts (base {})", claim_quote.tethered_cost_points, claim_quote.base_cost_points), AMBER))
                .child(metric_tile("Daily Erosion", format!("-{} corr / -{} lone", erosion_corr.effective_hp_loss, erosion_lone.effective_hp_loss), if r.status_code >= 2 { CRIMSON } else { EMERALD })),
        )
        .child(
            text(format!(
                "6h ({}x): {} {} · {} {} · {}",
                harvest.effective_weather_mult,
                harvest.primary_qty,
                blood_ffi::produce_label(harvest.primary_produce_code),
                harvest.secondary_qty,
                blood_ffi::produce_label(harvest.secondary_produce_code),
                if tier_gate.needs_neighbor_support == 1 { "Co-op T3+" } else { "Ready" }
            ))
            .w_full()
            .font(CAPTION)
            .color(INK_MUTED),
        );

    let workshop_card = col()
        .w_full()
        .padding(10.0)
        .gap(6.0)
        .radius(radius::MD)
        .fill(BG_CARD)
        .border(1.0, BORDER_SUBTLE)
        .child(
            row().w_full().items_center()
                .child(text("CIRCULAR WORKSHOP").font(type_::LABEL).color(INK_PRIMARY))
                .child(el().grow(1.0))
                .child(text(format!("Seeds:{seeds_qty} Biochar:{biochar_qty} Wax:{wax_qty}")).font(CAPTION.mono()).color(INK_MUTED)),
        )
        .child(
            row().w_full().gap(5.0)
                .child(chip_button("craft-bombs", "Seed Bombs", seeds_qty >= 2 && biochar_qty >= 1, AMBER, AMBER_DIM, |st| {
                    #[cfg(not(target_arch = "wasm32"))]
                    st.trigger_craft("wildfire_seed_bombs");
                }))
                .child(chip_button("craft-compost", "Compost", biochar_qty >= 2 && seeds_qty >= 1, EMERALD, EMERALD_DIM, |st| {
                    #[cfg(not(target_arch = "wasm32"))]
                    st.trigger_craft("canopy_compost");
                }))
                .child(chip_button("craft-pod", "Shield Pod", biochar_qty >= 1 && wax_qty >= 1 && seeds_qty >= 2, SKY, BG_CHIP, |st| {
                    #[cfg(not(target_arch = "wasm32"))]
                    st.trigger_craft("solar_acoustic_pod");
                })),
        );

    let treasury_card = col()
        .w_full()
        .padding(10.0)
        .gap(6.0)
        .radius(radius::MD)
        .fill(BG_CARD)
        .border(1.0, BORDER_SUBTLE)
        .child(
            row().w_full().items_center()
                .child(text("50 / 45 / 5 TREASURY").font(type_::LABEL).color(INK_PRIMARY))
                .child(el().grow(1.0))
                .child(text("100% Direct Rewild").font(CAPTION).color(EMERALD)),
        )
        .child(
            row().w_full().gap(5.0)
                .child(metric_tile("50% Rewild", format!("{:.1} XPI", treasury.reforestation_atoms as f64 / 1_000_000.0), EMERALD))
                .child(metric_tile("45% Guardians", format!("{:.1} XPI", treasury.guardians_atoms as f64 / 1_000_000.0), SKY))
                .child(metric_tile("5% Dev/Host", format!("{:.1} XPI", treasury.dev_ops_atoms as f64 / 1_000_000.0), INK_MUTED)),
        );

    let pairing_card = col()
        .w_full()
        .padding(10.0)
        .gap(6.0)
        .radius(radius::MD)
        .fill(BG_CARD)
        .border(1.0, BORDER_SUBTLE)
        .child(text("PAIR WEB QUIZ GUARDIAN").font(type_::LABEL).color(INK_PRIMARY))
        .child(
            row().w_full().gap(6.0).items_center()
                .child(
                    text_input(&s.pair_input, type_::BODY.mono())
                        .key("pair-code-input")
                        .label("6-character Guardian pairing code")
                        .placeholder("e.g. A7K9M2", INK_MUTED)
                        .color(INK_PRIMARY)
                        .grow(1.0)
                        .h(30.0)
                        .px(9.0)
                        .radius(radius::SM)
                        .fill(BG_PANEL)
                        .border(1.0, BORDER_SUBTLE)
                        .on_edit(|st: &mut AppState| &mut st.pair_input)
                        .on_submit(|st: &mut AppState, _| {
                            #[cfg(not(target_arch = "wasm32"))]
                            st.trigger_pair_redeem();
                        }),
                )
                .child(chip_button("btn-pair", "Pair", true, EMERALD, EMERALD_DIM, |st| {
                    #[cfg(not(target_arch = "wasm32"))]
                    st.trigger_pair_redeem();
                })),
        )
        .child(
            text(match &s.paired {
                Some(g) => format!("{} · {} pts · {} trees", g.handle, g.eco_points, g.total_trees_planted),
                None => "6-char code from https://save.land/play unlocks live actions.".to_string(),
            })
            .w_full()
            .font(CAPTION)
            .color(if s.paired.is_some() { EMERALD } else { INK_MUTED }),
        );

    let right_pane = col()
        .w(424.0)
        .h_full()
        .gap(8.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(reality_card)
        .child(inspector_card)
        .child(workshop_card)
        .child(treasury_card)
        .child(pairing_card);

    col()
        .w_full()
        .h_full()
        .fill(BG_VOID)
        .child(header)
        .child(
            row()
                .w_full()
                .grow(1.0)
                .padding(10.0)
                .gap(10.0)
                .child(left_pane)
                .child(right_pane),
        )
}

fn main() {
    let mut spec = AppSpec::<AppState> {
        scenes: &[
            ("orbital", |s| {
                s.view_mode = ViewMode::Orbital;
                s.focus_marker(0);
                s.cam_lat = 16.0;
                s.cam_lng = 104.0;
                s.zoom = 2.48;
                s.apply_scenario(ScenarioMode::Harmony);
            }),
            ("vietnam", |s| {
                s.view_mode = ViewMode::Orbital;
                s.focus_marker(0);
                s.cam_lat = 14.2;
                s.cam_lng = 106.5;
                s.zoom = 1.66;
                s.apply_scenario(ScenarioMode::Harmony);
            }),
            ("diorama", |s| {
                s.seed_gameplay_scene();
                s.focus_marker(0);
                s.view_mode = ViewMode::Diorama;
                s.diorama_yaw = 0.54;
                s.diorama_pitch = 0.60;
                s.diorama_dist = 15.6;
                s.apply_scenario(ScenarioMode::Harmony);
                s.rebuild_diorama(false);
            }),
            ("amazon", |s| {
                s.seed_gameplay_scene();
                s.focus_marker(1);
                s.view_mode = ViewMode::Diorama;
                s.diorama_yaw = 0.44;
                s.diorama_pitch = 0.60;
                s.diorama_dist = 15.6;
                s.apply_scenario(ScenarioMode::Harmony);
                s.rebuild_diorama(false);
            }),
            ("redline", |s| {
                s.view_mode = ViewMode::Orbital;
                s.focus_marker(1);
                s.cam_lat = -8.0;
                s.cam_lng = -58.0;
                s.zoom = 2.25;
                s.apply_scenario(ScenarioMode::Redline);
            }),
            ("redline-diorama", |s| {
                s.seed_gameplay_scene();
                s.focus_marker(7);
                s.view_mode = ViewMode::Diorama;
                s.diorama_yaw = 0.58;
                s.diorama_pitch = 0.58;
                s.diorama_dist = 15.4;
                s.apply_scenario(ScenarioMode::Redline);
                s.rebuild_diorama(false);
            }),
        ],
        ..AppSpec::new("Save Land 3D — Natural Earth + Pure Blood + Rune", (1280.0, 800.0), AppState::new, view)
    };

    #[cfg(not(target_arch = "wasm32"))]
    {
        spec.setup = Some(|s: &mut AppState, waker| s.bg.set_waker(waker));
        spec.poll = Some(|s: &mut AppState, _, _tx: &mut Tx| {
            let Some(update) = s.bg.take() else { return false };
            s.busy = false;
            match update {
                BgUpdate::Sync(Ok(snap)) => {
                    s.snapshot = snap;
                    s.markers_version = s.markers_version.wrapping_add(1);
                    s.status_banner = format!(
                        "Synced {} · B_real {:.2}/d · Erosion {:.2}x",
                        s.snapshot.viewer_label,
                        s.snapshot.reality_result.b_real_daily,
                        s.snapshot.reality_result.erosion_multiplier,
                    );
                    s.persist_cache_async();
                }
                BgUpdate::Sync(Err(err)) => {
                    s.status_banner = format!("Offline atlas active ({err})");
                }
                BgUpdate::Pair(Ok((guardian, inv))) => {
                    s.status_banner = format!("Paired Guardian {} ({} pts)!", guardian.handle, guardian.eco_points);
                    s.paired = Some(guardian);
                    if !inv.is_empty() {
                        s.inventory = inv;
                    }
                    s.persist_cache_async();
                }
                BgUpdate::Pair(Err(err)) => {
                    s.status_banner = err;
                }
                BgUpdate::Action(Ok(outcome)) => {
                    s.status_banner = outcome.message;
                    if let Some(g) = outcome.updated_guardian {
                        s.paired = Some(g);
                    }
                    if let Some(inv) = outcome.updated_inventory {
                        s.inventory = inv;
                    }
                    if let Some(snap) = outcome.refreshed_snapshot {
                        s.snapshot = snap;
                        s.markers_version = s.markers_version.wrapping_add(1);
                    }
                    s.persist_cache_async();
                }
                BgUpdate::Action(Err(err)) => {
                    s.status_banner = format!("Action blocked: {err}");
                }
                BgUpdate::Dem(dem_grid) => {
                    let is_fire = s.selected_marker().is_some_and(|m| m.kind > 1.5);
                    s.status_banner = format!("Terrain updated: {}", dem_grid.source);
                    self_apply_dem(s, dem_grid, is_fire);
                }
                BgUpdate::Search(Ok(places)) if !places.is_empty() => {
                    s.search_results = places;
                }
                BgUpdate::Search(_) => {}
            }
            true
        });
    }

    App::new(spec)
        .compositor(globe_gfx::GlobeCompositor::new())
        .run();
}

#[cfg(not(target_arch = "wasm32"))]
fn self_apply_dem(s: &mut AppState, dem_grid: LocalDemGrid, is_fire: bool) {
    s.dem = dem_grid;
    s.diorama = mesh_gen::build_diorama_scene(
        &s.dem,
        is_fire,
        s.snapshot.reality_result.overshoot_ratio as f32,
    );
    s.diorama_version = s.diorama_version.wrapping_add(1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::compose::{Compositor, Frame};
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
    use rune::{Env, Runtime};

    #[test]
    fn pure_blood_ffi_parity_matches_live_save_land() {
        let raw_live = r#"{"dayKey":"2026-12-30","faoGrossLossMha":10.9,"faoExpansionMha":6.78,"wildfireCount":50,"co2Ppm":432.0,"communityTrees30d":1,"communityTreesAllTime":1,"pioneerFloorDaily":15.0,"vGameDaily":0.0,"bufferPct":20}"#;
        let res = blood_ffi::compute_reality_json(raw_live).expect("Blood JSON decode");
        assert_eq!(res.status_code, 0);
        assert!((res.b_real_daily - 12.46).abs() < 1e-9);
        assert!((res.allowed_daily_rate - 14.95).abs() < 1e-9);

        let split = blood_ffi::split_treasury(105_000_000, 50, 5, false);
        assert_eq!(split.reforestation_atoms, 52_500_000);
        assert_eq!(split.guardians_atoms, 47_250_000);
        assert_eq!(split.dev_ops_atoms, 5_250_000);
        assert_eq!(blood_ffi::classify_biome(10.823, 106.6296, 12), 1);
        assert!(blood_ffi::can_craft(0, 2, 2));
        assert!(!blood_ffi::can_craft(0, 1, 2));
        assert!(blood_ffi::can_craft(2, 3, 1));
    }

    #[test]
    fn orbital_raycast_center_round_trips_real_coordinates() {
        for (lat, lng) in [(10.823, 106.6296), (-3.119, -60.0217), (38.7223, -9.1393)] {
            let (hit_lat, hit_lng) =
                globe_gfx::screen_point_to_lat_lng(400.0, 300.0, 800.0, 600.0, lat, lng, 2.30)
                    .expect("center hits globe");
            assert!(
                (hit_lat - lat).abs() < 0.05 && (hit_lng - lng).abs() < 0.05,
                "expected ({lat}, {lng}), got ({hit_lat}, {hit_lng})"
            );
        }
        assert!(globe_gfx::screen_point_to_lat_lng(2.0, 2.0, 800.0, 600.0, 0.0, 0.0, 2.50).is_none());
    }

    #[test]
    fn diorama_generates_37_hexes_with_rich_3d_trees_and_offline_city_search() {
        let dem = terrain::fallback_dem_for(10.823, 106.6296, 12, 1);
        let mesh = mesh_gen::build_diorama_scene(&dem, false, 0.0);
        assert_eq!(mesh.hexes.len(), 37);
        assert!(
            mesh.vertices.len() > 25_000,
            "expected lush 3D forest geometry (>25k verts), got {}",
            mesh.vertices.len()
        );
        let hanoi = world_cities::search_offline("Hanoi", 5);
        assert!(!hanoi.is_empty());
        assert!((hanoi[0].lat - 21.0285).abs() < 0.2);
    }

    #[test]
    fn session_cache_round_trips_guardian_and_inventory() {
        let dir = std::env::temp_dir().join(format!("save-land-cache-test-{}", std::process::id()));
        let file = dir.join("session.json");
        let original = CachedSession {
            guardian: Some(PairedGuardian {
                guardian_id: "g_test_42".to_string(),
                handle: "MekongSteward".to_string(),
                eco_points: 120,
                total_trees_planted: 9,
            }),
            inventory: vec![InventorySlot {
                key: "wildfire_seed_bombs".to_string(),
                label: "Seed Bombs".to_string(),
                qty: 2,
                crafted: true,
            }],
            last_synced_label: Some("Live".to_string()),
        };
        cache::save_session_to(&file, &original).expect("save cache");
        let loaded = cache::load_session_from(&file).expect("load cache");
        assert_eq!(loaded.guardian.unwrap().eco_points, 120);
        assert_eq!(loaded.inventory.len(), 1);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn rune_ui_zooms_between_orbital_and_sanctuary_diorama() {
        let env = Env { system_dark: true, scale: 1.0 };
        let mut rt = Runtime::new(AppState::new_clean(), view, (1280.0, 800.0), env);
        rt.frame(0.0);
        assert_eq!(rt.state.view_mode, ViewMode::Orbital);

        let (zx, zy) = rt.find("btn-zoom-in").expect("Zoom + button");
        let z0 = rt.state.zoom;
        rt.pointer_down(zx, zy);
        rt.pointer_up(zx, zy);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.zoom < z0);

        let (mx, my) = rt.find("btn-mode-toggle").expect("Enter Sanctuary button");
        rt.pointer_down(mx, my);
        rt.pointer_up(mx, my);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.view_mode, ViewMode::Diorama);

        // Return to Globe
        let (bx, by) = rt.find("btn-mode-toggle").expect("Back to Globe button");
        rt.pointer_down(bx, by);
        rt.pointer_up(bx, by);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.view_mode, ViewMode::Orbital);
    }

    #[test]
    fn headless_gpu_renders_real_earth_and_3d_diorama() {
        let Ok(gpu) = Gpu::try_with_features(
            Gpu::instance(),
            None,
            globe_gfx::GlobeCompositor::default().features(),
        ) else {
            return;
        };
        let (w, h) = (960u32, 600u32);
        let mut rt = Runtime::new(
            AppState::new_clean(),
            view,
            (w as f32, h as f32),
            Env { system_dark: true, scale: 1.0 },
        );
        let mut ui = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        ui.attach_text(&mut rt.text.atlas);
        let off = Offscreen::new(&gpu.device, w, h);
        let mut comp = globe_gfx::GlobeCompositor::new();

        let render_once = |comp: &mut globe_gfx::GlobeCompositor,
                           rt: &mut Runtime<AppState>,
                           ui: &mut Renderer|
         -> Vec<u8> {
            rt.frame(0.0);
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            let mut frame = Frame {
                device: &gpu.device,
                queue: &gpu.queue,
                encoder: &mut encoder,
                target: &off.view,
                format: OFFSCREEN_FORMAT,
                size: (off.width, off.height),
                dt: 0.0,
                update_ms: 0.0,
                rt,
                ui,
            };
            comp.render(&mut frame);
            off.copy(&mut encoder);
            ui.submit(&gpu.queue, encoder);
            off.read(&gpu.device)
        };

        let orbital_px = render_once(&mut comp, &mut rt, &mut ui);
        rt.state.enter_diorama();
        let diorama_px = render_once(&mut comp, &mut rt, &mut ui);
        assert_ne!(orbital_px, diorama_px, "Orbital Earth and 3D Diorama must render distinct frames");
    }
}
