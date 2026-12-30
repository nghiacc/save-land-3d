//! Low-carbon local disk session cache for Save Land 3D.
//!
//! Persists paired Guardian identity + inventory + last reality snapshot in the platform
//! user cache directory (`~/.cache/save-land-3d` on Linux, `%LOCALAPPDATA%\save-land-3d`
//! on Windows) so returning players skip redundant network transfers and never re-pair.
//!
//! All disk writes happen on background worker threads — never inside the UI frame loop.

use std::path::{Path, PathBuf};

use crate::api::{InventorySlot, PairedGuardian};

#[derive(Clone, Debug, Default)]
pub struct CachedSession {
    pub guardian: Option<PairedGuardian>,
    pub inventory: Vec<InventorySlot>,
    pub last_synced_label: Option<String>,
}

pub fn default_cache_path() -> Option<PathBuf> {
    Some(rune::dirs::AppDirs::new("save-land-3d")?.cache().join("session.json"))
}

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

pub fn serialize_session(session: &CachedSession) -> String {
    let mut json = String::from("{");
    if let Some(g) = &session.guardian {
        json.push_str(&format!(
            r#""guardian":{{"id":"{}","handle":"{}","eco_points":{},"total_trees_planted":{}}},"#,
            escape_json(&g.guardian_id),
            escape_json(&g.handle),
            g.eco_points,
            g.total_trees_planted,
        ));
    } else {
        json.push_str(r#""guardian":null,"#);
    }

    json.push_str(r#""inventory":["#);
    for (idx, item) in session.inventory.iter().enumerate() {
        if idx > 0 {
            json.push(',');
        }
        json.push_str(&format!(
            r#"{{"key":"{}","label":"{}","qty":{},"crafted":{}}}"#,
            escape_json(&item.key),
            escape_json(&item.label),
            item.qty,
            if item.crafted { "true" } else { "false" },
        ));
    }
    json.push_str("],");

    if let Some(lbl) = &session.last_synced_label {
        json.push_str(&format!(r#""last_synced_label":"{}""#, escape_json(lbl)));
    } else {
        json.push_str(r#""last_synced_label":null"#);
    }
    json.push('}');
    json
}

pub fn parse_session(raw: &str) -> Result<CachedSession, String> {
    let doc = rune_json::parse(raw).map_err(|e| format!("Invalid cache JSON: {e}"))?;
    let root = doc.root();

    let guardian = root.get("guardian").and_then(|g| {
        let id = g.get("id")?.as_str()?.to_owned();
        if id.is_empty() {
            return None;
        }
        let handle = g
            .get("handle")
            .and_then(|v| v.as_str())
            .unwrap_or("Guardian")
            .to_owned();
        let eco_points = g
            .get("eco_points")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let total_trees_planted = g
            .get("total_trees_planted")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        Some(PairedGuardian {
            guardian_id: id,
            handle,
            eco_points,
            total_trees_planted,
        })
    });

    let mut inventory = Vec::new();
    if let Some(items) = root.get("inventory").and_then(|n| n.iter_array()) {
        for item in items {
            let Some(key) = item.get("key").and_then(|v| v.as_str()) else {
                continue;
            };
            let label = item
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or(key)
                .to_owned();
            let qty = item.get("qty").and_then(|v| v.as_u64()).unwrap_or(0);
            let crafted = item.get("crafted").and_then(|v| v.as_bool()).unwrap_or(false);
            if qty > 0 {
                inventory.push(InventorySlot {
                    key: key.to_owned(),
                    label,
                    qty,
                    crafted,
                });
            }
        }
    }

    let last_synced_label = root
        .get("last_synced_label")
        .and_then(|v| v.as_str())
        .map(str::to_owned);

    Ok(CachedSession {
        guardian,
        inventory,
        last_synced_label,
    })
}

pub fn load_session_from(path: &Path) -> Option<CachedSession> {
    let raw = std::fs::read_to_string(path).ok()?;
    parse_session(&raw).ok()
}

pub fn save_session_to(path: &Path, session: &CachedSession) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create cache dir: {e}"))?;
    }
    let body = serialize_session(session);
    std::fs::write(path, body).map_err(|e| format!("write cache: {e}"))
}
