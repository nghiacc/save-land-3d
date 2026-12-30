//! Save Land 3D — Pure Blood `0.0.27` Core + Rune (`wgpu`) Cross-Platform Biosphere Client.
//!
//! - Interactive 3D WGS84 Biosphere Earth rendered inside `rune::effect(globe_gfx::GLOBE_SLOT)`
//! - Click anywhere on Earth to inspect & claim unclaimed land or interact with living corridors
//!   and active NASA EONET wildfires (`claim`, `tend`, `support`, `harvest`, `craft`, `deploy`, `relief`)
//! - All Reality Tether (`20%` buffer, `3.0x` cap), anti-dominance (`10 * 2.5^k`), multi-strata
//!   harvest, and `50% / 45% / 5%` treasury math executes inside Pure Blood via C-ABI
//! - Hardened Rust `rustls` TLS (`ureq`) talks to authoritative `https://save.land/api/globe/*`
//!   with low-carbon local session persistence (`cache.rs`)

mod api;
mod blood_ffi;
mod cache;
mod globe_gfx;

use std::f32::consts::PI;

use api::{ActionOutcome, DEFAULT_API_BASE, InventorySlot, PairedGuardian, SyncSnapshot};
use blood_ffi::HarvestInputC;
use cache::CachedSession;
use rune::tok::{TextStyle, radius, space, type_};
use rune::{
    App, AppSpec, Color, Cursor, Cx, El, Latest, Phase, ScrollSpec, TextEdit, Tx, col, el, row,
    text, text_input,
};

const CAPTION: TextStyle = TextStyle::new(11.0, 450.0);

// Editorial Biosphere Dark Palette (OLED-friendly low-power earth tones)
const BG_VOID: Color = Color { r: 0.039, g: 0.059, b: 0.067, a: 1.0 };
const BG_PANEL: Color = Color { r: 0.063, g: 0.094, b: 0.106, a: 1.0 };
const BG_CARD: Color = Color { r: 0.086, g: 0.129, b: 0.145, a: 1.0 };
const BG_CHIP: Color = Color { r: 0.114, g: 0.165, b: 0.184, a: 1.0 };
const BORDER_SUBTLE: Color = Color { r: 0.165, g: 0.243, b: 0.263, a: 1.0 };
const INK_PRIMARY: Color = Color { r: 0.925, g: 0.957, b: 0.945, a: 1.0 };
const INK_MUTED: Color = Color { r: 0.624, g: 0.722, b: 0.710, a: 1.0 };
const EMERALD: Color = Color { r: 0.180, g: 0.800, b: 0.520, a: 1.0 };
const EMERALD_DIM: Color = Color { r: 0.082, g: 0.275, b: 0.200, a: 1.0 };
const AMBER: Color = Color { r: 0.945, g: 0.640, b: 0.180, a: 1.0 };
const AMBER_DIM: Color = Color { r: 0.300, g: 0.195, b: 0.065, a: 1.0 };
const CRIMSON: Color = Color { r: 0.945, g: 0.295, b: 0.220, a: 1.0 };
const CRIMSON_DIM: Color = Color { r: 0.320, g: 0.090, b: 0.075, a: 1.0 };
const SKY: Color = Color { r: 0.340, g: 0.740, b: 0.920, a: 1.0 };

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ScenarioMode {
    Harmony,
    Surge,
    Redline,
    Healed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectedTarget {
    /// Focused on an existing living parcel or active NASA EONET wildfire pin (`snapshot.markers[idx]`).
    Marker(usize),
    /// Clicked directly on unclaimed Earth coordinates via 3D ray-sphere picking.
    Unclaimed { lat_e4: i32, lng_e4: i32 },
}

enum BgUpdate {
    Sync(Result<SyncSnapshot, String>),
    Pair(Result<(PairedGuardian, Vec<InventorySlot>), String>),
    Action(Result<ActionOutcome, String>),
}

pub struct AppState {
    pub snapshot: SyncSnapshot,
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub auto_rotate: bool,
    drag_start: [f32; 2],
    pub target: SelectedTarget,
    pub selected_lat: f64,
    pub selected_lng: f64,
    pub selected_elev_m: i32,
    pub selected_label: String,
    pub selected_subtitle: String,
    pub owned_parcels_sim: u64,
    pub scenario: ScenarioMode,
    pub pair_input: TextEdit,
    pub paired: Option<PairedGuardian>,
    pub inventory: Vec<InventorySlot>,
    pub status_banner: String,
    pub busy: bool,
    #[cfg(not(target_arch = "wasm32"))]
    bg: Latest<BgUpdate>,
}

fn yaw_pitch_for(lat_deg: f64, lng_deg: f64) -> (f32, f32) {
    let lat_rad = (lat_deg as f32) * (PI / 180.0);
    let lng_rad = (lng_deg as f32) * (PI / 180.0);
    (PI * 0.5 - lng_rad, -lat_rad.clamp(-1.2, 1.2))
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
        // Hydrate cached Guardian session on interactive launches (keep headless `--snap` deterministic).
        if !rune::is_headless()
            && let Some(path) = cache::default_cache_path()
            && let Some(cached) = cache::load_session_from(&path)
        {
            if let Some(g) = cached.guardian {
                state.status_banner = format!(
                    "Restored cached Guardian {} ({} pts) · Ready to sync",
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
        let (yaw, pitch) = yaw_pitch_for(first.lat, first.lng);
        Self {
            snapshot,
            yaw,
            pitch,
            zoom: 2.46,
            auto_rotate: true,
            drag_start: [yaw, pitch],
            target: SelectedTarget::Marker(0),
            selected_lat: first.lat,
            selected_lng: first.lng,
            selected_elev_m: first.elevation_m,
            selected_label: first.label,
            selected_subtitle: first.subtitle,
            owned_parcels_sim: 1,
            scenario: ScenarioMode::Harmony,
            pair_input: TextEdit::new(""),
            paired: None,
            inventory: Vec::new(),
            status_banner: "Pure Blood 0.0.27 core active · Click Earth to pick any location"
                .to_string(),
            busy: false,
            #[cfg(not(target_arch = "wasm32"))]
            bg: Latest::default(),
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
            let (yaw, pitch) = yaw_pitch_for(m.lat, m.lng);
            self.yaw = yaw;
            self.pitch = pitch;
            self.auto_rotate = false;
        }
    }

    fn pick_globe_coordinate(&mut self, lat: f64, lng: f64) {
        // Snap onto an existing sanctuary or NASA wildfire pin if clicked within 7 degrees.
        let mut best: Option<(usize, f64)> = None;
        for (idx, m) in self.snapshot.markers.iter().enumerate() {
            let d = angular_dist_deg(lat, lng, m.lat, m.lng);
            if d <= 7.0 && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((idx, d));
            }
        }
        if let Some((idx, _)) = best {
            self.focus_marker(idx);
            self.status_banner = format!("Selected {} on Earth", self.selected_label);
            return;
        }

        let clamped_lat = lat.clamp(-85.0, 85.0);
        let elev = estimate_elevation_m(clamped_lat, lng);
        let biome_code = blood_ffi::classify_biome(clamped_lat, lng, elev);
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
            "Unclaimed Land ({:.2}°{}, {:.2}°{})",
            clamped_lat.abs(),
            ns,
            lng.abs(),
            ew
        );
        self.selected_subtitle = format!("First-Mover H3 Parcel · {}", blood_ffi::biome_label(biome_code));
        self.status_banner = format!(
            "Targeted unclaimed {} ({:.2}°, {:.2}°) — ready to claim!",
            blood_ffi::biome_label(biome_code),
            clamped_lat,
            lng
        );
    }

    fn selected_marker(&self) -> Option<&api::GlobeMarker> {
        match self.target {
            SelectedTarget::Marker(idx) => self.snapshot.markers.get(idx),
            SelectedTarget::Unclaimed { .. } => None,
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
                    "Planetary Redline (3.0x cap): real-world reforestation needed!".to_string();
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
    }

    fn seed_gameplay_scene(&mut self) {
        self.paired = Some(PairedGuardian {
            guardian_id: "g_native_demo".to_string(),
            handle: "CanopyKeeper".to_string(),
            eco_points: 85,
            total_trees_planted: 14,
        });
        self.inventory = vec![
            InventorySlot {
                key: "heirloom_seeds".to_string(),
                label: "Heirloom Seeds".to_string(),
                qty: 4,
                crafted: false,
            },
            InventorySlot {
                key: "biochar_carbon".to_string(),
                label: "Biochar".to_string(),
                qty: 3,
                crafted: false,
            },
            InventorySlot {
                key: "wildflower_wax".to_string(),
                label: "Beeswax".to_string(),
                qty: 2,
                crafted: false,
            },
            InventorySlot {
                key: "wildfire_seed_bombs".to_string(),
                label: "Seed Bombs".to_string(),
                qty: 1,
                crafted: true,
            },
            InventorySlot {
                key: "solar_acoustic_pod".to_string(),
                label: "Acoustic Pod".to_string(),
                qty: 1,
                crafted: true,
            },
        ];
        // Focus on the Amazon Frontier NASA Wildfire Pin (index 7 in default markers)
        self.focus_marker(7);
        self.apply_scenario(ScenarioMode::Surge);
        self.status_banner =
            "Paired CanopyKeeper (85 pts) · Wildfire relief & seed bombs ready!".to_string();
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
        let Some(gid) = self.require_guardian_id("claiming a parcel") else {
            return;
        };
        let lat = self.selected_lat;
        let lng = self.selected_lng;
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
        let Some(gid) = self.require_guardian_id("tending a sanctuary") else {
            return;
        };
        let Some(h3) = self.selected_marker().map(|m| m.h3_index.clone()).filter(|s| !s.is_empty()) else {
            self.status_banner = "Select a claimed forest parcel first.".to_string();
            return;
        };
        self.busy = true;
        self.status_banner = format!("Tending parcel {h3}…");
        self.bg.request((gid, h3), |(gid, h3)| {
            BgUpdate::Action(api::tend_parcel(DEFAULT_API_BASE, &gid, &h3))
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn trigger_support_selected(&mut self) {
        let Some(gid) = self.require_guardian_id("supporting a neighbor") else {
            return;
        };
        let Some(h3) = self.selected_marker().map(|m| m.h3_index.clone()).filter(|s| !s.is_empty()) else {
            self.status_banner = "Select a neighbor forest corridor first.".to_string();
            return;
        };
        self.busy = true;
        self.status_banner = format!("Supporting neighbor corridor {h3} (0 pts, unpenalized)…");
        self.bg.request((gid, h3), |(gid, h3)| {
            BgUpdate::Action(api::support_neighbor(DEFAULT_API_BASE, &gid, &h3))
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn trigger_harvest_selected(&mut self) {
        let Some(gid) = self.require_guardian_id("harvesting forest produces") else {
            return;
        };
        let Some(h3) = self.selected_marker().map(|m| m.h3_index.clone()).filter(|s| !s.is_empty()) else {
            self.status_banner = "Select your claimed parcel to harvest.".to_string();
            return;
        };
        self.busy = true;
        self.status_banner = format!("Harvesting multi-strata produces from {h3}…");
        self.bg.request((gid, h3), |(gid, h3)| {
            BgUpdate::Action(api::harvest_parcel(DEFAULT_API_BASE, &gid, &h3))
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn trigger_craft(&mut self, recipe_key: &'static str) {
        let Some(gid) = self.require_guardian_id("crafting ecological goods") else {
            return;
        };
        self.busy = true;
        self.status_banner = format!("Crafting {recipe_key}…");
        self.bg.request((gid, recipe_key), |(gid, key)| {
            BgUpdate::Action(api::craft_item(DEFAULT_API_BASE, &gid, key))
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn trigger_deploy_item(&mut self, item_key: &'static str, onto_wildfire: bool) {
        let Some(gid) = self.require_guardian_id("deploying crafted tools") else {
            return;
        };
        let target_eonet = if onto_wildfire {
            self.selected_marker()
                .map(|m| m.eonet_id.clone())
                .filter(|s| !s.is_empty())
        } else {
            None
        };
        let target_h3 = if !onto_wildfire {
            self.selected_marker()
                .map(|m| m.h3_index.clone())
                .filter(|s| !s.is_empty())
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
        self.status_banner = format!("Deploying {item_key}…");
        self.bg.request((gid, item_key, target_h3, target_eonet), |(gid, key, h3, eonet)| {
            BgUpdate::Action(api::deploy_crafted_item(
                DEFAULT_API_BASE,
                &gid,
                key,
                h3.as_deref(),
                eonet.as_deref(),
            ))
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn trigger_wildfire_relief(&mut self, points: u64) {
        let Some(gid) = self.require_guardian_id("sending wildfire relief") else {
            return;
        };
        let Some(eonet_id) = self
            .selected_marker()
            .map(|m| m.eonet_id.clone())
            .filter(|s| !s.is_empty())
        else {
            self.status_banner = "Select an active NASA Wildfire pin first.".to_string();
            return;
        };
        self.busy = true;
        self.status_banner = format!("Sending +{points} Wildfire Relief to {eonet_id}…");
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

    // Pure Blood live calculations for the selected Earth location & treasury!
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
    let can_craft_seed_bombs = blood_ffi::can_craft(2, seeds_qty, biochar_qty)
        || (seeds_qty >= 2 && biochar_qty >= 1);
    let treasury = blood_ffi::split_treasury(s.snapshot.weekly_gross_atoms, 50, 5, false);

    // Determine context of current Earth selection (Wildfire Pin vs Own Parcel vs Neighbor vs Unclaimed)
    let active_marker = s.selected_marker();
    let is_wildfire = active_marker.is_some_and(|m| m.kind > 1.5);
    let is_owned_by_me = active_marker.is_some_and(|m| {
        m.kind < 1.5
            && s.paired
                .as_ref()
                .is_some_and(|g| !m.owner_id.is_empty() && m.owner_id == g.guardian_id)
    });
    let is_neighbor_parcel = active_marker.is_some_and(|m| m.kind < 1.5 && !is_owned_by_me);

    // Header Bar
    let header = row()
        .w_full()
        .h(50.0)
        .px(16.0)
        .items_center()
        .gap(space::S3)
        .fill(BG_PANEL)
        .border(1.0, BORDER_SUBTLE)
        .child(
            row().items_center().gap(8.0)
                .child(el().size(11.0, 11.0).radius(6.0).fill(status_fg))
                .child(text("SAVE LAND 3D").font(type_::TITLE).color(INK_PRIMARY))
                .child(
                    el().px(8.0)
                        .h(22.0)
                        .center()
                        .radius(radius::SM)
                        .fill(EMERALD_DIM)
                        .border(1.0, EMERALD)
                        .child(text("Pure Blood 0.0.27 + Rune wgpu").font(CAPTION).color(EMERALD)),
                ),
        )
        .child(el().grow(1.0))
        .child(
            text(match &s.paired {
                Some(g) => format!("{} · {} pts · {} trees", g.handle, g.eco_points, g.total_trees_planted),
                None => s.snapshot.source_label.clone(),
            })
            .font(CAPTION)
            .color(if s.paired.is_some() { EMERALD } else { INK_MUTED }),
        )
        .child(chip_button(
            "btn-spin",
            if s.auto_rotate { "Pause Orbit" } else { "Auto Orbit" },
            s.auto_rotate,
            SKY,
            BG_CHIP,
            |st| st.auto_rotate = !st.auto_rotate,
        ))
        .child(chip_button(
            "btn-sync-live",
            if s.busy { "Syncing…" } else { "Sync Live save.land" },
            false,
            EMERALD,
            EMERALD_DIM,
            |st| {
                #[cfg(not(target_arch = "wasm32"))]
                st.trigger_live_sync();
            },
        ));

    // Left Column: 3D WGS84 Globe Canvas + Click-to-Pick Raycast + Orbit/Zoom
    let globe_viewport = el()
        .key("globe-viewport")
        .w_full()
        .grow(1.0)
        .radius(radius::LG)
        .fill(BG_VOID)
        .border(1.0, if r.status_code >= 3 { CRIMSON } else { BORDER_SUBTLE })
        .clip_rounded(radius::LG)
        .cursor(Cursor::Grab)
        .on_drag(|st: &mut AppState, d, _tx| match d.phase {
            Phase::Down => {
                st.drag_start = [st.yaw, st.pitch];
                st.auto_rotate = false;
            }
            Phase::Move => {
                if d.dx.abs() >= 3.0 || d.dy.abs() >= 3.0 {
                    st.yaw = st.drag_start[0] - d.dx * 0.008;
                    st.pitch = (st.drag_start[1] + d.dy * 0.008).clamp(-1.25, 1.25);
                }
            }
            Phase::Up => {
                if d.dx.abs() < 4.0 && d.dy.abs() < 4.0 {
                    if let Some((lat, lng)) = globe_gfx::screen_point_to_lat_lng(
                        d.x, d.y, d.w, d.h, st.yaw, st.pitch, st.zoom,
                    ) {
                        st.pick_globe_coordinate(lat, lng);
                    }
                } else {
                    st.yaw = st.drag_start[0] - d.dx * 0.008;
                    st.pitch = (st.drag_start[1] + d.dy * 0.008).clamp(-1.25, 1.25);
                }
            }
        })
        .on_wheel(|st: &mut AppState, ev, _tx| {
            st.zoom = (st.zoom + ev.dy * 0.0025).clamp(1.60, 3.40);
            true
        })
        .child(
            rune::effect(globe_gfx::GLOBE_SLOT)
                .key("globe-canvas")
                .w_full()
                .h_full(),
        )
        .child(
            row()
                .absolute(14.0, 14.0)
                .px(12.0)
                .py(7.0)
                .gap(10.0)
                .items_center()
                .radius(radius::MD)
                .fill(status_bg)
                .border(1.0, status_fg)
                .child(el().size(8.0, 8.0).radius(4.0).fill(status_fg))
                .child(
                    text(format!(
                        "{status_tag} · Erosion {:.2}x · B_real {:.2}/d vs V_game {:.1}/d (+{}% buf)",
                        r.erosion_multiplier,
                        r.b_real_daily,
                        r.v_game_daily,
                        s.snapshot.reality_input.buffer_pct
                    ))
                    .font(type_::LABEL.mono())
                    .color(INK_PRIMARY),
                ),
        )
        .child(
            row()
                .absolute(14.0, 52.0)
                .px(10.0)
                .py(5.0)
                .gap(10.0)
                .items_center()
                .radius(radius::SM)
                .fill(Color { r: 0.04, g: 0.06, b: 0.07, a: 0.82 })
                .border(1.0, BORDER_SUBTLE)
                .child(
                    row().items_center().gap(5.0)
                        .child(el().size(7.0, 7.0).radius(4.0).fill(EMERALD))
                        .child(text("Corridors").font(CAPTION).color(INK_MUTED)),
                )
                .child(
                    row().items_center().gap(5.0)
                        .child(el().size(7.0, 7.0).radius(4.0).fill(CRIMSON))
                        .child(text("Wildfires").font(CAPTION).color(INK_MUTED)),
                )
                .child(text("Click Earth to target · Drag orbit · Scroll zoom").font(CAPTION).color(INK_MUTED)),
        );

    // Quick-focus biome + NASA Wildfire Watch strip along bottom of globe pane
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
        let (acc, bg) = if fire_accent {
            (CRIMSON, CRIMSON_DIM)
        } else {
            (EMERALD, EMERALD_DIM)
        };
        focus_bar = focus_bar.child(chip_button(key, label, active, acc, bg, move |st| {
            st.focus_marker(idx);
        }));
    }

    let left_pane = col()
        .grow(1.52)
        .h_full()
        .gap(9.0)
        .child(globe_viewport)
        .child(focus_bar)
        .child(
            row()
                .w_full()
                .px(10.0)
                .py(6.0)
                .radius(radius::SM)
                .fill(BG_PANEL)
                .border(1.0, BORDER_SUBTLE)
                .child(text(&s.status_banner).font(CAPTION).color(INK_MUTED)),
        );

    // Context-sensitive live Gameplay Action Row for the selected Earth location
    let action_row = if is_wildfire {
        let relief_label = format!(
            "Send Relief (5 pts · {}/{})",
            active_marker.map(|m| m.relief_points).unwrap_or(0),
            active_marker.map(|m| m.relief_target).unwrap_or(100)
        );
        let bomb_label = format!("Drop Seed Bombs ({seed_bombs_qty})");
        row().w_full().gap(6.0)
            .child(chip_button("act-relief", &relief_label, true, CRIMSON, CRIMSON_DIM, |st| {
                #[cfg(not(target_arch = "wasm32"))]
                st.trigger_wildfire_relief(5);
            }))
            .child(chip_button("act-drop-bombs", &bomb_label, seed_bombs_qty > 0, AMBER, AMBER_DIM, |st| {
                #[cfg(not(target_arch = "wasm32"))]
                st.trigger_deploy_item("wildfire_seed_bombs", true);
            }))
    } else if is_owned_by_me {
        row().w_full().gap(6.0)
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
        row().w_full().gap(6.0)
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
        row().w_full().gap(6.0).child(chip_button(
            "act-claim",
            &claim_label,
            true,
            EMERALD,
            EMERALD_DIM,
            |st| {
                #[cfg(not(target_arch = "wasm32"))]
                st.trigger_claim_here();
            },
        ))
    };

    // Right Column: Command Deck
    let reality_card = col()
        .w_full()
        .padding(10.0)
        .gap(7.0)
        .radius(radius::MD)
        .fill(BG_CARD)
        .border(1.0, status_fg)
        .child(
            row().w_full().items_center().gap(8.0)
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
            text(format!("Biome (Pure Blood): {biome_name} · {}", s.selected_subtitle))
                .w_full()
                .font(CAPTION)
                .color(if is_wildfire { AMBER } else { EMERALD }),
        )
        .child(action_row)
        .child(
            row().w_full().gap(5.0)
                .child(metric_tile(
                    "Exp Claim Cost",
                    format!("{} pts (base {})", claim_quote.tethered_cost_points, claim_quote.base_cost_points),
                    AMBER,
                ))
                .child(metric_tile(
                    "Daily Erosion",
                    format!("-{} corr / -{} lone", erosion_corr.effective_hp_loss, erosion_lone.effective_hp_loss),
                    if r.status_code >= 2 { CRIMSON } else { EMERALD },
                )),
        )
        .child(
            text(format!(
                "6h Harvest ({}x): {}× {} + {}× {} · {}",
                harvest.effective_weather_mult,
                harvest.primary_qty,
                blood_ffi::produce_label(harvest.primary_produce_code),
                harvest.secondary_qty,
                blood_ffi::produce_label(harvest.secondary_produce_code),
                if tier_gate.needs_neighbor_support == 1 { "Tier 3+ Co-op" } else { "Ready" }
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
                .child(text("CIRCULAR FOREST WORKSHOP").font(type_::LABEL).color(INK_PRIMARY))
                .child(el().grow(1.0))
                .child(
                    text(format!("Seeds:{seeds_qty} Biochar:{biochar_qty} Wax:{wax_qty}"))
                        .font(CAPTION.mono())
                        .color(INK_MUTED),
                ),
        )
        .child(
            row().w_full().gap(5.0)
                .child(chip_button("craft-bombs", "Craft Seed Bombs", can_craft_seed_bombs, AMBER, AMBER_DIM, |st| {
                    #[cfg(not(target_arch = "wasm32"))]
                    st.trigger_craft("wildfire_seed_bombs");
                }))
                .child(chip_button("craft-compost", "Craft Compost", biochar_qty >= 2 && seeds_qty >= 1, EMERALD, EMERALD_DIM, |st| {
                    #[cfg(not(target_arch = "wasm32"))]
                    st.trigger_craft("canopy_compost");
                }))
                .child(chip_button("craft-pod", "Craft Pod", biochar_qty >= 1 && wax_qty >= 1 && seeds_qty >= 2, SKY, BG_CHIP, |st| {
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
                .child(text("50 / 45 / 5 TREASURY SPLIT").font(type_::LABEL).color(INK_PRIMARY))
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
        .gap(7.0)
        .radius(radius::MD)
        .fill(BG_CARD)
        .border(1.0, BORDER_SUBTLE)
        .child(text("PAIR WEB QUIZ GUARDIAN (6-CHAR CODE)").font(type_::LABEL).color(INK_PRIMARY))
        .child(
            row().w_full().gap(6.0).items_center()
                .child(
                    text_input(&s.pair_input, type_::BODY.mono())
                        .key("pair-code-input")
                        .label("6-character Guardian pairing code")
                        .placeholder("e.g. A7K9M2", INK_MUTED)
                        .color(INK_PRIMARY)
                        .grow(1.0)
                        .h(32.0)
                        .px(10.0)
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
                Some(g) => format!(
                    "Paired & Cached: {} · {} pts · {} trees",
                    g.handle, g.eco_points, g.total_trees_planted
                ),
                None => "Generate a 15-min code at https://save.land/play to enable live actions."
                    .to_string(),
            })
            .w_full()
            .font(CAPTION)
            .color(if s.paired.is_some() { EMERALD } else { INK_MUTED }),
        );

    let right_pane = col()
        .w(438.0)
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
            ("harmony", |s| {
                s.focus_marker(0);
                s.apply_scenario(ScenarioMode::Harmony);
            }),
            ("surge", |s| {
                s.focus_marker(1);
                s.apply_scenario(ScenarioMode::Surge);
            }),
            ("redline", |s| {
                s.focus_marker(1);
                s.apply_scenario(ScenarioMode::Redline);
            }),
            ("healed", |s| {
                s.focus_marker(1);
                s.apply_scenario(ScenarioMode::Healed);
            }),
            ("gameplay", |s| {
                s.seed_gameplay_scene();
            }),
        ],
        ..AppSpec::new("Save Land 3D — Pure Blood + Rune", (1280.0, 800.0), AppState::new, view)
    };

    #[cfg(not(target_arch = "wasm32"))]
    {
        spec.setup = Some(|s: &mut AppState, waker| s.bg.set_waker(waker));
        spec.poll = Some(|s: &mut AppState, _, _tx: &mut Tx| {
            let Some(update) = s.bg.take() else {
                return false;
            };
            s.busy = false;
            match update {
                BgUpdate::Sync(Ok(snap)) => {
                    s.snapshot = snap;
                    s.status_banner = format!(
                        "Synced {} · B_real {:.2}/d · Erosion {:.2}x",
                        s.snapshot.viewer_label,
                        s.snapshot.reality_result.b_real_daily,
                        s.snapshot.reality_result.erosion_multiplier,
                    );
                    s.persist_cache_async();
                }
                BgUpdate::Sync(Err(err)) => {
                    s.status_banner = format!("Offline fallback active ({err})");
                }
                BgUpdate::Pair(Ok((guardian, inv))) => {
                    s.status_banner = format!(
                        "Paired Guardian {} ({} pts)! Live 3D actions unlocked.",
                        guardian.handle, guardian.eco_points
                    );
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
                    }
                    s.persist_cache_async();
                }
                BgUpdate::Action(Err(err)) => {
                    s.status_banner = format!("Action blocked: {err}");
                }
            }
            true
        });
    }

    App::new(spec)
        .compositor(globe_gfx::GlobeCompositor::new())
        .run();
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

        let q = blood_ffi::quote_claim(3, 1, 2.0);
        assert_eq!(q.base_cost_points, 156);
        assert_eq!(q.tethered_cost_points, 312);
        assert_eq!(q.watershed_allowed, 1);

        let lone = blood_ffi::compute_erosion(80, false, false, 2.0);
        let corr = blood_ffi::compute_erosion(80, true, false, 2.0);
        assert_eq!(lone.effective_hp_loss, 24);
        assert_eq!(corr.effective_hp_loss, 14);

        let tier = blood_ffi::evaluate_tier(2, 200, 0, 0, 1, 0);
        assert_eq!(tier.ready_to_upgrade, 0);
        assert_eq!(tier.needs_neighbor_support, 1);

        assert_eq!(blood_ffi::classify_biome(10.823, 106.6296, 12), 1);
        assert!(blood_ffi::can_craft(0, 2, 2));
        assert!(!blood_ffi::can_craft(0, 1, 2));
    }

    #[test]
    fn raycast_center_round_trips_focused_lat_lng() {
        for (lat, lng) in [(10.823, 106.6296), (-3.119, -60.0217), (38.7223, -9.1393)] {
            let (yaw, pitch) = yaw_pitch_for(lat, lng);
            let (hit_lat, hit_lng) =
                globe_gfx::screen_point_to_lat_lng(400.0, 300.0, 800.0, 600.0, yaw, pitch, 2.46)
                    .expect("center hits globe");
            assert!(
                (hit_lat - lat).abs() < 0.05 && (hit_lng - lng).abs() < 0.05,
                "expected ({lat}, {lng}), got ({hit_lat}, {hit_lng})"
            );
        }
        // Corner far in deep space misses the sphere cleanly
        assert!(
            globe_gfx::screen_point_to_lat_lng(4.0, 4.0, 800.0, 600.0, 0.0, 0.0, 2.46).is_none()
        );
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
            inventory: vec![
                InventorySlot {
                    key: "heirloom_seeds".to_string(),
                    label: "Heirloom Seeds".to_string(),
                    qty: 5,
                    crafted: false,
                },
                InventorySlot {
                    key: "wildfire_seed_bombs".to_string(),
                    label: "Seed Bombs".to_string(),
                    qty: 2,
                    crafted: true,
                },
            ],
            last_synced_label: Some("Live Sync · https://save.land".to_string()),
        };

        cache::save_session_to(&file, &original).expect("save cache");
        let loaded = cache::load_session_from(&file).expect("load cache");
        let g = loaded.guardian.expect("guardian restored");
        assert_eq!(g.guardian_id, "g_test_42");
        assert_eq!(g.handle, "MekongSteward");
        assert_eq!(g.eco_points, 120);
        assert_eq!(loaded.inventory.len(), 2);
        assert_eq!(loaded.inventory[1].key, "wildfire_seed_bombs");
        assert!(loaded.inventory[1].crafted);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn rune_ui_switches_reality_scenarios_and_rotates_globe() {
        let env = Env { system_dark: true, scale: 1.0 };
        let mut rt = Runtime::new(AppState::new_clean(), view, (1280.0, 800.0), env);
        rt.frame(0.0);
        assert_eq!(rt.state.snapshot.reality_result.status_code, 0);

        let (rx, ry) = rt.find("sc-redline").expect("Redline button present");
        rt.pointer_down(rx, ry);
        rt.pointer_up(rx, ry);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.snapshot.reality_result.status_code, 3);
        assert!((rt.state.snapshot.reality_result.erosion_multiplier - 3.0).abs() < 1e-6);

        let (hx, hy) = rt.find("sc-healed").expect("+10k Trees button present");
        rt.pointer_down(hx, hy);
        rt.pointer_up(hx, hy);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.snapshot.reality_result.status_code, 0);

        let prev_yaw = rt.state.yaw;
        let (ax, ay) = rt.find("focus-1").expect("Amazon focus button");
        rt.pointer_down(ax, ay);
        rt.pointer_up(ax, ay);
        rt.frame(1.0 / 60.0);
        assert_ne!(rt.state.yaw, prev_yaw);
        assert_eq!(rt.state.target, SelectedTarget::Marker(1));
    }

    #[test]
    fn gameplay_ui_switches_target_modes_and_wildfire_controls() {
        let env = Env { system_dark: true, scale: 1.0 };
        let mut state = AppState::new_clean();
        state.seed_gameplay_scene();
        let mut rt = Runtime::new(state, view, (1280.0, 800.0), env);
        rt.frame(0.0);

        // Wildfire focus exposes Send Relief & Drop Seed Bombs buttons
        assert!(rt.find("act-relief").is_some());
        assert!(rt.find("act-drop-bombs").is_some());

        // Switching to a neighbor sanctuary switches actions to Support Neighbor & Shield Pod
        let (nx, ny) = rt.find("focus-0").expect("HCMC focus");
        rt.pointer_down(nx, ny);
        rt.pointer_up(nx, ny);
        rt.frame(1.0 / 60.0);
        assert!(rt.find("act-support").is_some());
        assert!(rt.find("act-pod").is_some());

        // Click an unclaimed area on the 3D globe viewport (~120pt off-center from HCMC) -> raycast picks unclaimed Earth & shows Claim Here!
        let rect = rt.presented("globe-viewport").expect("globe-viewport").0;
        let click_x = rect[0] + rect[2] * 0.5 + 115.0;
        let click_y = rect[1] + rect[3] * 0.5 - 65.0;
        rt.pointer_down(click_x, click_y);
        rt.pointer_up(click_x, click_y);
        rt.frame(1.0 / 60.0);
        assert!(
            matches!(rt.state.target, SelectedTarget::Unclaimed { .. }),
            "expected Unclaimed target after off-center globe click, got {:?}",
            rt.state.target
        );
        assert!(rt.find("act-claim").is_some());
    }

    #[test]
    fn headless_gpu_renders_distinct_harmony_vs_redline_earth() {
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

        rt.state.focus_marker(1);
        rt.state.apply_scenario(ScenarioMode::Harmony);
        let harmony_px = render_once(&mut comp, &mut rt, &mut ui);
        let rect = rt.presented("globe-canvas").expect("globe-canvas laid out").0;

        rt.state.apply_scenario(ScenarioMode::Redline);
        let redline_px = render_once(&mut comp, &mut rt, &mut ui);

        let x0 = (rect[0].max(0.0) as u32).min(w - 1);
        let y0 = (rect[1].max(0.0) as u32).min(h - 1);
        let x1 = ((rect[0] + rect[2]) as u32).min(w);
        let y1 = ((rect[1] + rect[3]) as u32).min(h);
        let mut harm_r: u64 = 0;
        let mut harm_g: u64 = 0;
        let mut red_r: u64 = 0;
        for y in (y0..y1).step_by(2) {
            for x in (x0..x1).step_by(2) {
                let i = ((y * w + x) * 4) as usize;
                harm_r += harmony_px[i] as u64;
                harm_g += harmony_px[i + 1] as u64;
                red_r += redline_px[i] as u64;
            }
        }
        assert!(harm_g > 0, "3D globe slot rendered real pixels");
        assert!(
            red_r > harm_r,
            "Redline heat-storm atmosphere must shift redder than Harmony ({red_r} vs {harm_r})"
        );
    }
}
