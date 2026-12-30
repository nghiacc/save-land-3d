//! Authoritative `https://save.land` HTTPS client:
//! - Live Reality Tether & Global 3D state sync (`GET /api/globe/reality`, `/api/globe/state`)
//! - 6-character Guardian Pairing (`POST /api/guardian/pair-redeem`)
//! - Interactive Gameplay Mutations (`claim`, `tend`, `support`, `harvest`, `craft`,
//!   `deploy-item`, `relief`, and `inventory`)
//!
//! Uses hardened Rust `rustls` TLS via `ureq` (never Blood's pre-alpha `std.crypto`/`tls`).

use crate::blood_ffi::{self, RealityInputC, RealityResultC};

pub const DEFAULT_API_BASE: &str = "https://save.land";

#[derive(Clone, Debug)]
pub struct GlobeMarker {
    /// H3 Res-8 index for living parcels (`""` for wildfire pins or unclaimed points).
    pub h3_index: String,
    /// NASA EONET ID for wildfire pins (`""` for living parcels).
    pub eonet_id: String,
    pub owner_id: String,
    pub label: String,
    pub subtitle: String,
    pub lat: f64,
    pub lng: f64,
    pub elevation_m: i32,
    /// `1.0` = living Guardian forest sanctuary, `2.0` = active NASA EONET wildfire pin.
    pub kind: f32,
    pub intensity: f32,
    pub tier: u8,
    pub health: u64,
    pub corridor_neighbors: u64,
    pub relief_points: u64,
    pub relief_target: u64,
}

#[derive(Clone, Debug)]
pub struct InventorySlot {
    pub key: String,
    pub label: String,
    pub qty: u64,
    pub crafted: bool,
}

#[derive(Clone, Debug)]
pub struct SyncSnapshot {
    pub reality_input: RealityInputC,
    pub reality_result: RealityResultC,
    pub markers: Vec<GlobeMarker>,
    pub source_label: String,
    pub viewer_label: String,
    pub weekly_gross_atoms: u64,
}

#[derive(Clone, Debug)]
pub struct PairedGuardian {
    pub guardian_id: String,
    pub handle: String,
    pub eco_points: u64,
    pub total_trees_planted: u64,
}

#[derive(Clone, Debug)]
pub struct ActionOutcome {
    pub message: String,
    pub updated_guardian: Option<PairedGuardian>,
    pub updated_inventory: Option<Vec<InventorySlot>>,
    pub refreshed_snapshot: Option<SyncSnapshot>,
}

/// Curated low-carbon offline biosphere snapshot hydrated through Pure Blood `0.0.27`.
pub fn default_offline_snapshot() -> SyncSnapshot {
    let reality_input = RealityInputC {
        wildfire_count: 18,
        co2_ppm: 426.4,
        community_trees_30d: 1200,
        community_trees_all_time: 1200,
        v_game_daily: 12.0,
        buffer_pct: 20,
        pioneer_floor_daily: 15.0,
        fao_gross_loss_mha: 10.9,
        fao_expansion_mha: 6.78,
    };
    let reality_result = blood_ffi::compute_reality(reality_input);

    let markers = vec![
        GlobeMarker {
            h3_index: "8865b56603fffff".to_string(),
            eonet_id: String::new(),
            owner_id: "seed_mekong_steward".to_string(),
            label: "Mekong Blue-Carbon Delta".to_string(),
            subtitle: "Ho Chi Minh City · VN".to_string(),
            lat: 10.823,
            lng: 106.6296,
            elevation_m: 12,
            kind: 1.0,
            intensity: 1.0,
            tier: 3,
            health: 94,
            corridor_neighbors: 3,
            relief_points: 0,
            relief_target: 0,
        },
        GlobeMarker {
            h3_index: "8880222481fffff".to_string(),
            eonet_id: String::new(),
            owner_id: "seed_amazon_steward".to_string(),
            label: "Manaus Canopy Corridor".to_string(),
            subtitle: "Amazon Basin · BR".to_string(),
            lat: -3.119,
            lng: -60.0217,
            elevation_m: 55,
            kind: 1.0,
            intensity: 1.0,
            tier: 3,
            health: 96,
            corridor_neighbors: 4,
            relief_points: 0,
            relief_target: 0,
        },
        GlobeMarker {
            h3_index: "8828f00811fffff".to_string(),
            eonet_id: String::new(),
            owner_id: "seed_cascadia_steward".to_string(),
            label: "Cascadia Watershed Ridge".to_string(),
            subtitle: "Pacific Northwest · US".to_string(),
            lat: 45.5152,
            lng: -122.6784,
            elevation_m: 185,
            kind: 1.0,
            intensity: 0.85,
            tier: 2,
            health: 91,
            corridor_neighbors: 2,
            relief_points: 0,
            relief_target: 0,
        },
        GlobeMarker {
            h3_index: "8839220981fffff".to_string(),
            eonet_id: String::new(),
            owner_id: "seed_iberia_steward".to_string(),
            label: "Iberian Cork Montado".to_string(),
            subtitle: "Lisbon Watershed · PT".to_string(),
            lat: 38.7223,
            lng: -9.1393,
            elevation_m: 92,
            kind: 1.0,
            intensity: 0.85,
            tier: 2,
            health: 89,
            corridor_neighbors: 2,
            relief_points: 0,
            relief_target: 0,
        },
        GlobeMarker {
            h3_index: "882e608981fffff".to_string(),
            eonet_id: String::new(),
            owner_id: "seed_kyoto_steward".to_string(),
            label: "Kyoto Cedar Satoyama".to_string(),
            subtitle: "Kansai Mountains · JP".to_string(),
            lat: 35.0116,
            lng: 135.7681,
            elevation_m: 310,
            kind: 1.0,
            intensity: 0.95,
            tier: 3,
            health: 95,
            corridor_neighbors: 3,
            relief_points: 0,
            relief_target: 0,
        },
        GlobeMarker {
            h3_index: "887a6e0001fffff".to_string(),
            eonet_id: String::new(),
            owner_id: "seed_rift_steward".to_string(),
            label: "Karura Native Agroforest".to_string(),
            subtitle: "Nairobi Highlands · KE".to_string(),
            lat: -1.2921,
            lng: 36.8219,
            elevation_m: 1680,
            kind: 1.0,
            intensity: 0.85,
            tier: 2,
            health: 90,
            corridor_neighbors: 2,
            relief_points: 0,
            relief_target: 0,
        },
        GlobeMarker {
            h3_index: "882b8d1001fffff".to_string(),
            eonet_id: String::new(),
            owner_id: "seed_boreal_steward".to_string(),
            label: "Laurentian Maple Commons".to_string(),
            subtitle: "Quebec Boreal · CA".to_string(),
            lat: 45.5017,
            lng: -73.5673,
            elevation_m: 140,
            kind: 1.0,
            intensity: 0.80,
            tier: 2,
            health: 88,
            corridor_neighbors: 1,
            relief_points: 0,
            relief_target: 0,
        },
        GlobeMarker {
            h3_index: String::new(),
            eonet_id: "SEED_FIRE_AMAZON".to_string(),
            owner_id: String::new(),
            label: "Amazon Frontier Smoke Watch".to_string(),
            subtitle: "NASA EONET Wildfire Pin".to_string(),
            lat: -8.7619,
            lng: -63.9039,
            elevation_m: 95,
            kind: 2.0,
            intensity: 1.0,
            tier: 0,
            health: 0,
            corridor_neighbors: 0,
            relief_points: 25,
            relief_target: 100,
        },
        GlobeMarker {
            h3_index: String::new(),
            eonet_id: "SEED_FIRE_SIERRA".to_string(),
            owner_id: String::new(),
            label: "Western Sierra Dry Canopy".to_string(),
            subtitle: "NASA EONET Wildfire Pin".to_string(),
            lat: 39.1638,
            lng: -120.1419,
            elevation_m: 1350,
            kind: 2.0,
            intensity: 0.9,
            tier: 0,
            health: 0,
            corridor_neighbors: 0,
            relief_points: 15,
            relief_target: 100,
        },
        GlobeMarker {
            h3_index: String::new(),
            eonet_id: "SEED_FIRE_OUTBACK".to_string(),
            owner_id: String::new(),
            label: "Northern Savanna Brushfire".to_string(),
            subtitle: "NASA EONET Wildfire Pin".to_string(),
            lat: -14.4652,
            lng: 132.2635,
            elevation_m: 120,
            kind: 2.0,
            intensity: 0.85,
            tier: 0,
            health: 0,
            corridor_neighbors: 0,
            relief_points: 10,
            relief_target: 100,
        },
        GlobeMarker {
            h3_index: String::new(),
            eonet_id: "SEED_FIRE_MED".to_string(),
            owner_id: String::new(),
            label: "Aegean Pine Ridge Watch".to_string(),
            subtitle: "NASA EONET Wildfire Pin".to_string(),
            lat: 38.2466,
            lng: 23.8103,
            elevation_m: 260,
            kind: 2.0,
            intensity: 0.8,
            tier: 0,
            health: 0,
            corridor_neighbors: 0,
            relief_points: 20,
            relief_target: 100,
        },
    ];

    SyncSnapshot {
        reality_input,
        reality_result,
        markers,
        source_label: "Local Biosphere Snapshot · Pure Blood 0.0.27".to_string(),
        viewer_label: "Global Biosphere (Offline Ready)".to_string(),
        weekly_gross_atoms: 100_000_000,
    }
}

pub fn biome_species_wire_key(biome_code: u8) -> &'static str {
    match biome_code {
        0 => "cacao_bamboo",
        1 => "mangrove",
        2 => "cork_oak",
        3 => "oak",
        4 => "maple",
        5 => "acacia_argan",
        _ => "alpine_cedar",
    }
}

fn json_f64(node: rune_json::Node<'_>, key: &str, fallback: f64) -> f64 {
    node.get(key)
        .and_then(|n| n.as_f64())
        .filter(|v| v.is_finite())
        .unwrap_or(fallback)
}

fn json_u64(node: rune_json::Node<'_>, key: &str, fallback: u64) -> u64 {
    node.get(key)
        .and_then(|n| n.as_f64())
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| v.round() as u64)
        .unwrap_or(fallback)
}

fn json_str(node: rune_json::Node<'_>, key: &str, fallback: &str) -> String {
    node.get(key)
        .and_then(|n| n.as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| fallback.to_string())
}

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' | '\r' | '\t' => out.push(' '),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

fn parse_guardian_node(g: rune_json::Node<'_>) -> Option<PairedGuardian> {
    let id = json_str(g, "id", "");
    if id.is_empty() {
        return None;
    }
    Some(PairedGuardian {
        guardian_id: id,
        handle: json_str(g, "handle", "Guardian"),
        eco_points: json_u64(g, "eco_points", 0),
        total_trees_planted: json_u64(g, "total_trees_planted", 0),
    })
}

fn parse_inventory_node(root: rune_json::Node<'_>) -> Vec<InventorySlot> {
    let items_node = root
        .get("items")
        .or_else(|| root.get("inventory").and_then(|inv| inv.get("items")));
    let Some(arr) = items_node.and_then(|n| n.iter_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr {
        let key = json_str(item, "item_key", "");
        let key = if key.is_empty() {
            json_str(item, "key", "")
        } else {
            key
        };
        let qty = json_u64(item, "qty", 0);
        if key.is_empty() || qty == 0 {
            continue;
        }
        let label = json_str(item, "label", &key);
        let tier = json_str(item, "tier", "raw");
        out.push(InventorySlot {
            key,
            label,
            qty,
            crafted: tier == "crafted",
        });
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
fn build_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(9)))
        .http_status_as_error(false)
        .build()
        .new_agent()
}

#[cfg(not(target_arch = "wasm32"))]
fn post_json_checked(base_url: &str, path: &str, payload: &str) -> Result<String, String> {
    let base = base_url.trim_end_matches('/');
    let agent = build_agent();
    let mut resp = agent
        .post(&format!("{base}{path}"))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .header("User-Agent", "save-land-3d/0.1 (PureBlood+Rune)")
        .send(payload)
        .map_err(|e| format!("Network error on {path}: {e}"))?;
    let status = resp.status().as_u16();
    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("Read error on {path}: {e}"))?;
    if status >= 400 {
        if let Ok(doc) = rune_json::parse(&body)
            && let Some(err) = doc.root().get("error").and_then(|v| v.as_str())
        {
            return Err(err.to_owned());
        }
        return Err(format!("Server returned HTTP {status} on {path}"));
    }
    Ok(body)
}

#[cfg(not(target_arch = "wasm32"))]
fn get_json_checked(base_url: &str, path: &str) -> Result<String, String> {
    let base = base_url.trim_end_matches('/');
    let agent = build_agent();
    let mut resp = agent
        .get(&format!("{base}{path}"))
        .header("Accept", "application/json")
        .header("User-Agent", "save-land-3d/0.1 (PureBlood+Rune)")
        .call()
        .map_err(|e| format!("Network error on {path}: {e}"))?;
    let status = resp.status().as_u16();
    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("Read error on {path}: {e}"))?;
    if status >= 400 {
        if let Ok(doc) = rune_json::parse(&body)
            && let Some(err) = doc.root().get("error").and_then(|v| v.as_str())
        {
            return Err(err.to_owned());
        }
        return Err(format!("Server returned HTTP {status} on {path}"));
    }
    Ok(body)
}

/// Fetches live Reality Tether + Global 3D Parcels & NASA Wildfires from `https://save.land`
/// over hardened Rust `rustls` TLS and verifies the reality payload inside Pure Blood.
#[cfg(not(target_arch = "wasm32"))]
pub fn fetch_live_snapshot(base_url: &str) -> Result<SyncSnapshot, String> {
    let reality_body = get_json_checked(base_url, "/api/globe/reality")?;
    let reality_doc = rune_json::parse(&reality_body)
        .map_err(|e| format!("Parse /api/globe/reality JSON failed: {e}"))?;
    let r_node = reality_doc
        .root()
        .get("reality")
        .ok_or_else(|| "Missing `reality` object in API response".to_string())?;

    let reality_input = RealityInputC {
        wildfire_count: json_u64(r_node, "wildfireCount", 18),
        co2_ppm: json_f64(r_node, "co2Ppm", 426.4),
        community_trees_30d: json_u64(r_node, "communityTrees30d", 0),
        community_trees_all_time: json_u64(r_node, "communityTreesAllTime", 0),
        v_game_daily: json_f64(r_node, "vGameDaily", 0.0),
        buffer_pct: json_u64(r_node, "bufferPct", 20),
        pioneer_floor_daily: json_f64(r_node, "pioneerFloorDaily", 15.0),
        fao_gross_loss_mha: json_f64(r_node, "faoGrossLossMha", 10.9),
        fao_expansion_mha: json_f64(r_node, "faoExpansionMha", 6.78),
    };

    let day_key = json_str(r_node, "dayKey", "2026-12-30");
    let wire_reality_json = format!(
        r#"{{"dayKey":"{day_key}","faoGrossLossMha":{},"faoExpansionMha":{},"wildfireCount":{},"co2Ppm":{},"communityTrees30d":{},"communityTreesAllTime":{},"pioneerFloorDaily":{},"vGameDaily":{},"bufferPct":{}}}"#,
        reality_input.fao_gross_loss_mha,
        reality_input.fao_expansion_mha,
        reality_input.wildfire_count,
        reality_input.co2_ppm,
        reality_input.community_trees_30d,
        reality_input.community_trees_all_time,
        reality_input.pioneer_floor_daily,
        reality_input.v_game_daily,
        reality_input.buffer_pct,
    );
    let reality_result = blood_ffi::compute_reality_json(&wire_reality_json)
        .unwrap_or_else(|_| blood_ffi::compute_reality(reality_input));

    let weekly_gross_xpi = reality_doc
        .root()
        .get("weeklyPools")
        .and_then(|w| w.get("grossPoolXpi"))
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(100.0);
    let weekly_gross_atoms = (weekly_gross_xpi * 1_000_000.0).round() as u64;

    let mut snapshot = default_offline_snapshot();
    snapshot.reality_input = reality_input;
    snapshot.reality_result = reality_result;
    snapshot.weekly_gross_atoms = weekly_gross_atoms;
    snapshot.source_label = format!("Live Sync · {} (Pure Blood Verified)", base_url.trim_end_matches('/'));

    if let Ok(state_body) = get_json_checked(base_url, "/api/globe/state")
        && let Ok(state_doc) = rune_json::parse(&state_body)
    {
        let root = state_doc.root();
        if let Some(geo) = root.get("viewerGeo") {
            let city = json_str(geo, "city", "");
            let country = json_str(geo, "country", "");
            if !city.is_empty() {
                snapshot.viewer_label = format!("{city}, {country}");
            }
        }
        let mut live_markers = Vec::new();
        if let Some(parcels) = root.get("parcels").and_then(|p| p.iter_array()) {
            for item in parcels.take(20) {
                let lat = json_f64(item, "lat", 0.0);
                let lng = json_f64(item, "lng", 0.0);
                let tier = json_u64(item, "canopy_tier", 1).clamp(1, 5) as u8;
                let health = json_u64(item, "health", 88);
                let elev = json_f64(item, "elevation_m", 40.0).round() as i32;
                let corridor = json_u64(item, "corridorNeighbors", 0);
                live_markers.push(GlobeMarker {
                    h3_index: json_str(item, "h3_index", ""),
                    eonet_id: String::new(),
                    owner_id: json_str(item, "owner_id", ""),
                    label: json_str(item, "place_label", "Living Sanctuary"),
                    subtitle: json_str(item, "owner_handle", "Guardian"),
                    lat,
                    lng,
                    elevation_m: elev,
                    kind: 1.0,
                    intensity: (0.65 + (tier as f32) * 0.1).min(1.0),
                    tier,
                    health,
                    corridor_neighbors: corridor,
                    relief_points: 0,
                    relief_target: 0,
                });
            }
        }
        if let Some(fires) = root.get("wildfires").and_then(|f| f.iter_array()) {
            for item in fires.take(12) {
                let lat = json_f64(item, "lat", 0.0);
                let lng = json_f64(item, "lng", 0.0);
                live_markers.push(GlobeMarker {
                    h3_index: String::new(),
                    eonet_id: json_str(item, "eonet_id", ""),
                    owner_id: String::new(),
                    label: json_str(item, "title", "NASA Wildfire Alert"),
                    subtitle: "NASA EONET Live Pin".to_string(),
                    lat,
                    lng,
                    elevation_m: 150,
                    kind: 2.0,
                    intensity: 1.0,
                    tier: 0,
                    health: 0,
                    corridor_neighbors: 0,
                    relief_points: json_u64(item, "relief_points", 0),
                    relief_target: json_u64(item, "relief_target", 100),
                });
            }
        }
        if !live_markers.is_empty() {
            snapshot.markers = live_markers;
        }
    }

    Ok(snapshot)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn fetch_inventory(base_url: &str, guardian_id: &str) -> Result<Vec<InventorySlot>, String> {
    let body = get_json_checked(base_url, &format!("/api/globe/inventory?guardian_id={guardian_id}"))?;
    let doc = rune_json::parse(&body).map_err(|e| format!("Invalid inventory JSON: {e}"))?;
    Ok(parse_inventory_node(doc.root()))
}

/// Redeems a 6-character single-use Guardian pairing code generated on `https://save.land/play`.
#[cfg(not(target_arch = "wasm32"))]
pub fn redeem_pair_code(
    base_url: &str,
    raw_code: &str,
) -> Result<(PairedGuardian, Vec<InventorySlot>), String> {
    let clean = raw_code.trim().to_uppercase();
    if clean.len() != 6 || !clean.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("Enter a 6-character pairing code from save.land/play.".to_string());
    }
    let payload = format!(r#"{{"code":"{clean}"}}"#);
    let body = post_json_checked(base_url, "/api/guardian/pair-redeem", &payload)?;
    let doc = rune_json::parse(&body).map_err(|e| format!("Invalid pairing JSON: {e}"))?;
    let g_node = doc
        .root()
        .get("guardian")
        .ok_or_else(|| "Missing `guardian` object in pairing response".to_string())?;
    let guardian =
        parse_guardian_node(g_node).ok_or_else(|| "Empty guardian id in response".to_string())?;
    let inv = parse_inventory_node(doc.root());
    Ok((guardian, inv))
}

/// Claims a real-world H3 Res-8 parcel at `(lat, lng)` with anti-dominance & Reality Tether validation.
#[cfg(not(target_arch = "wasm32"))]
pub fn claim_parcel(
    base_url: &str,
    guardian_id: &str,
    lat: f64,
    lng: f64,
    species: &str,
    place_label: &str,
) -> Result<ActionOutcome, String> {
    let payload = format!(
        r#"{{"guardian_id":"{}","lat":{:.5},"lng":{:.5},"species":"{}","place_label":"{}"}}"#,
        escape_json_str(guardian_id),
        lat,
        lng,
        escape_json_str(species),
        escape_json_str(place_label),
    );
    let body = post_json_checked(base_url, "/api/globe/claim", &payload)?;
    let doc = rune_json::parse(&body).map_err(|e| format!("Parse claim response: {e}"))?;
    let root = doc.root();
    let updated_guardian = root.get("guardian").and_then(parse_guardian_node);
    let cost = json_u64(root, "costPoints", 10);
    let place = root
        .get("parcel")
        .map(|p| json_str(p, "place_label", place_label))
        .unwrap_or_else(|| place_label.to_string());
    let refreshed_snapshot = fetch_live_snapshot(base_url).ok();
    Ok(ActionOutcome {
        message: format!("Claimed {place} (-{cost} pts)! Living forest anchored on save.land."),
        updated_guardian,
        updated_inventory: None,
        refreshed_snapshot,
    })
}

/// Tends your own sanctuary (`POST /api/globe/tend`) — always unpenalized by Reality Overshoot.
#[cfg(not(target_arch = "wasm32"))]
pub fn tend_parcel(
    base_url: &str,
    guardian_id: &str,
    h3_index: &str,
) -> Result<ActionOutcome, String> {
    let payload = format!(
        r#"{{"guardian_id":"{}","h3_index":"{}"}}"#,
        escape_json_str(guardian_id),
        escape_json_str(h3_index),
    );
    let body = post_json_checked(base_url, "/api/globe/tend", &payload)?;
    let doc = rune_json::parse(&body).map_err(|e| format!("Parse tend response: {e}"))?;
    let updated_guardian = doc.root().get("guardian").and_then(parse_guardian_node);
    let refreshed_snapshot = fetch_live_snapshot(base_url).ok();
    Ok(ActionOutcome {
        message: format!("Tended parcel {h3_index}! Canopy health restored & +XP earned."),
        updated_guardian,
        updated_inventory: None,
        refreshed_snapshot,
    })
}

/// Supports a neighbor's corridor (`POST /api/globe/support`) — 0 cost, mutual XP, never penalized!
#[cfg(not(target_arch = "wasm32"))]
pub fn support_neighbor(
    base_url: &str,
    guardian_id: &str,
    h3_index: &str,
) -> Result<ActionOutcome, String> {
    let payload = format!(
        r#"{{"guardian_id":"{}","h3_index":"{}"}}"#,
        escape_json_str(guardian_id),
        escape_json_str(h3_index),
    );
    let body = post_json_checked(base_url, "/api/globe/support", &payload)?;
    let doc = rune_json::parse(&body).map_err(|e| format!("Parse support response: {e}"))?;
    let updated_guardian = doc.root().get("supporter").and_then(parse_guardian_node);
    let refreshed_snapshot = fetch_live_snapshot(base_url).ok();
    Ok(ActionOutcome {
        message: format!("Supported neighbor corridor {h3_index}! Shared Canopy XP boosted."),
        updated_guardian,
        updated_inventory: None,
        refreshed_snapshot,
    })
}

/// Harvests multi-strata produces (`POST /api/globe/harvest`) and refreshes Guardian inventory.
#[cfg(not(target_arch = "wasm32"))]
pub fn harvest_parcel(
    base_url: &str,
    guardian_id: &str,
    h3_index: &str,
) -> Result<ActionOutcome, String> {
    let payload = format!(
        r#"{{"guardian_id":"{}","h3_index":"{}"}}"#,
        escape_json_str(guardian_id),
        escape_json_str(h3_index),
    );
    let body = post_json_checked(base_url, "/api/globe/harvest", &payload)?;
    let doc = rune_json::parse(&body).map_err(|e| format!("Parse harvest response: {e}"))?;
    let total = json_u64(doc.root(), "totalUnits", 0);
    let inv = parse_inventory_node(doc.root());
    let updated_inventory = if inv.is_empty() {
        fetch_inventory(base_url, guardian_id).ok()
    } else {
        Some(inv)
    };
    Ok(ActionOutcome {
        message: format!("Harvested {total} sustainable forest produce units from {h3_index}!"),
        updated_guardian: None,
        updated_inventory,
        refreshed_snapshot: None,
    })
}

/// Crafts circular ecological tools (`POST /api/globe/craft`).
#[cfg(not(target_arch = "wasm32"))]
pub fn craft_item(
    base_url: &str,
    guardian_id: &str,
    recipe_key: &str,
) -> Result<ActionOutcome, String> {
    let payload = format!(
        r#"{{"guardian_id":"{}","recipe_key":"{}"}}"#,
        escape_json_str(guardian_id),
        escape_json_str(recipe_key),
    );
    let body = post_json_checked(base_url, "/api/globe/craft", &payload)?;
    let doc = rune_json::parse(&body).map_err(|e| format!("Parse craft response: {e}"))?;
    let inv = parse_inventory_node(doc.root());
    let updated_inventory = if inv.is_empty() {
        fetch_inventory(base_url, guardian_id).ok()
    } else {
        Some(inv)
    };
    Ok(ActionOutcome {
        message: format!("Crafted {recipe_key} in the circular forest workshop!"),
        updated_guardian: None,
        updated_inventory,
        refreshed_snapshot: None,
    })
}

/// Deploys a crafted item (`POST /api/globe/deploy-item`) onto a wildfire pin or sanctuary hex.
#[cfg(not(target_arch = "wasm32"))]
pub fn deploy_crafted_item(
    base_url: &str,
    guardian_id: &str,
    item_key: &str,
    target_h3: Option<&str>,
    target_eonet_id: Option<&str>,
) -> Result<ActionOutcome, String> {
    let target_field = if let Some(eonet) = target_eonet_id {
        format!(r#","target_eonet_id":"{}""#, escape_json_str(eonet))
    } else if let Some(h3) = target_h3 {
        format!(r#","target_h3":"{}""#, escape_json_str(h3))
    } else {
        String::new()
    };
    let payload = format!(
        r#"{{"guardian_id":"{}","item_key":"{}"{target_field}}}"#,
        escape_json_str(guardian_id),
        escape_json_str(item_key),
    );
    let body = post_json_checked(base_url, "/api/globe/deploy-item", &payload)?;
    let doc = rune_json::parse(&body).map_err(|e| format!("Parse deploy response: {e}"))?;
    let summary = json_str(doc.root(), "effectSummary", "Deployed crafted ecological item!");
    let inv = parse_inventory_node(doc.root());
    let updated_inventory = if inv.is_empty() {
        fetch_inventory(base_url, guardian_id).ok()
    } else {
        Some(inv)
    };
    let refreshed_snapshot = fetch_live_snapshot(base_url).ok();
    Ok(ActionOutcome {
        message: summary,
        updated_guardian: None,
        updated_inventory,
        refreshed_snapshot,
    })
}

/// Contributes Eco-Points directly to a live NASA EONET wildfire relief pin (`POST /api/globe/relief`).
#[cfg(not(target_arch = "wasm32"))]
pub fn send_wildfire_relief(
    base_url: &str,
    guardian_id: &str,
    eonet_id: &str,
    points: u64,
) -> Result<ActionOutcome, String> {
    let payload = format!(
        r#"{{"guardian_id":"{}","eonet_id":"{}","points":{points}}}"#,
        escape_json_str(guardian_id),
        escape_json_str(eonet_id),
    );
    let body = post_json_checked(base_url, "/api/globe/relief", &payload)?;
    let doc = rune_json::parse(&body).map_err(|e| format!("Parse relief response: {e}"))?;
    let updated_guardian = doc.root().get("guardian").and_then(parse_guardian_node);
    let refreshed_snapshot = fetch_live_snapshot(base_url).ok();
    Ok(ActionOutcome {
        message: format!("Sent +{points} Wildfire Relief to {eonet_id}! (Unpenalized by Reality Overshoot)"),
        updated_guardian,
        updated_inventory: None,
        refreshed_snapshot,
    })
}

#[derive(Clone, Debug)]
pub struct SearchPlace {
    pub name: String,
    pub lat: f64,
    pub lng: f64,
}

/// Queries live `https://save.land/api/globe/search?q=...` (and supplements with offline cities).
#[cfg(not(target_arch = "wasm32"))]
pub fn search_places(base_url: &str, raw_query: &str) -> Result<Vec<SearchPlace>, String> {
    let q = raw_query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let mut encoded = String::with_capacity(q.len() * 2);
    for b in q.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' {
            encoded.push(b as char);
        } else if b == b' ' {
            encoded.push('+');
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    let body = get_json_checked(base_url, &format!("/api/globe/search?q={encoded}"))?;
    let doc = rune_json::parse(&body).map_err(|e| format!("Parse search response: {e}"))?;
    let mut results = Vec::new();
    if let Some(arr) = doc.root().get("results").and_then(|r| r.iter_array()) {
        for item in arr.take(5) {
            let name = json_str(item, "name", "");
            let lat = json_f64(item, "lat", 0.0);
            let lng = json_f64(item, "lng", 0.0);
            if !name.is_empty() {
                results.push(SearchPlace { name, lat, lng });
            }
        }
    }
    Ok(results)
}
