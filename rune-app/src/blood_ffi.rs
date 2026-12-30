//! Safe Rust bridge to the Pure Blood `0.0.27` `save_land_core` C-ABI.
//!
//! Layout matches the auto-generated `blood-core/include/save_land_core.h` with compile-time
//! size checks so any struct drift fails compilation immediately.

use std::cell::Cell;
use std::ffi::CStr;
use std::os::raw::c_char;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RealityInputC {
    pub wildfire_count: u64,
    pub co2_ppm: f64,
    pub community_trees_30d: u64,
    pub community_trees_all_time: u64,
    pub v_game_daily: f64,
    pub buffer_pct: u64,
    pub pioneer_floor_daily: f64,
    pub fao_gross_loss_mha: f64,
    pub fao_expansion_mha: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RealityResultC {
    pub b_real_daily: f64,
    pub v_game_daily: f64,
    pub allowed_daily_rate: f64,
    pub overshoot_ratio: f64,
    pub erosion_multiplier: f64,
    pub expansion_multiplier: f64,
    pub macro_component_daily: f64,
    pub community_component_daily: f64,
    pub overshoot_pct: u64,
    pub trees_needed_for_harmony: u64,
    pub status_code: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TreasurySplitC {
    pub gross_atoms: u64,
    pub reforestation_atoms: u64,
    pub guardians_atoms: u64,
    pub dev_ops_atoms: u64,
    pub reforestation_pct: u64,
    pub guardians_pct: u64,
    pub dev_ops_pct: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ClaimQuoteC {
    pub owned_parcels: u64,
    pub base_cost_points: u64,
    pub tethered_cost_points: u64,
    pub watershed_parcels_owned: u64,
    pub watershed_allowed: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ErosionOutcomeC {
    pub base_hp_loss: u64,
    pub effective_hp_loss: u64,
    pub next_health: u64,
    pub reverted_to_barren: u8,
    pub corridor_shielded: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TierProgressC {
    pub current_tier: u8,
    pub next_tier: u8,
    pub ready_to_upgrade: u8,
    pub needs_neighbor_support: u8,
    pub needs_wildfire_relief: u8,
    pub missing_xp: u64,
    pub missing_watershed_guardians: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HarvestInputC {
    pub biome_code: u8,
    pub species_code: u8,
    pub weather_code: u8,
    pub canopy_tier: u8,
    pub understory_code: u8,
    pub floor_code: u8,
    pub weather_growth_mult: f64,
    pub corridor_neighbors: u64,
    pub health: u64,
    pub minutes_since_harvest: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct HarvestYieldC {
    pub primary_produce_code: u8,
    pub secondary_produce_code: u8,
    pub understory_produce_code: u8,
    pub floor_produce_code: u8,
    pub is_native_synergy: u8,
    pub primary_qty: u64,
    pub secondary_qty: u64,
    pub understory_qty: u64,
    pub floor_qty: u64,
    pub total_units: u64,
    pub max_stored_units: u64,
    pub effective_weather_mult: f64,
}

// Compile-time ABI parity checks matching `blood-core/include/save_land_core.h`.
const _: () = {
    assert!(std::mem::size_of::<RealityInputC>() == 72);
    assert!(std::mem::size_of::<RealityResultC>() == 88);
    assert!(std::mem::size_of::<TreasurySplitC>() == 56);
    assert!(std::mem::size_of::<ClaimQuoteC>() == 40);
    assert!(std::mem::size_of::<ErosionOutcomeC>() == 32);
    assert!(std::mem::size_of::<TierProgressC>() == 24);
    assert!(std::mem::size_of::<HarvestInputC>() == 40);
    assert!(std::mem::size_of::<HarvestYieldC>() == 64);
};

unsafe extern "C" {
    fn blood_thread_enter() -> i32;
    fn blood_thread_leave();
    fn blood_last_trap_code() -> i32;
    fn blood_last_trap_msg() -> *const c_char;

    fn save_land_compute_reality(input: *const RealityInputC) -> RealityResultC;
    fn save_land_compute_reality_json(
        raw_json_ptr: *const u8,
        raw_json_len: usize,
        out: *mut RealityResultC,
    ) -> i32;
    fn save_land_split_treasury(
        gross_atoms: u64,
        reforestation_pct: u64,
        dev_ops_pct: u64,
        is_direct_rewild_boost: u8,
    ) -> TreasurySplitC;
    fn save_land_quote_claim(
        current_owned_count: u64,
        watershed_parcels_owned: u64,
        expansion_multiplier: f64,
    ) -> ClaimQuoteC;
    fn save_land_compute_erosion(
        current_health: u64,
        in_corridor: u8,
        shielded: u8,
        erosion_multiplier: f64,
    ) -> ErosionOutcomeC;
    fn save_land_evaluate_tier(
        current_tier: u8,
        canopy_xp: u64,
        support_count: u64,
        corridor_neighbors: u64,
        watershed_guardians: u64,
        guardian_relief_count: u64,
    ) -> TierProgressC;
    fn save_land_classify_biome(lat: f64, lng: f64, elevation_m: i32) -> u8;
    fn save_land_compute_harvest(input: *const HarvestInputC) -> HarvestYieldC;
    #[cfg_attr(not(test), allow(dead_code))]
    fn save_land_can_craft(recipe_code: u8, have_a: u64, have_b: u64) -> u8;
}

struct ThreadGuard;
impl Drop for ThreadGuard {
    fn drop(&mut self) {
        // SAFETY: paired with `blood_thread_enter()` registered on this thread.
        unsafe { blood_thread_leave() };
    }
}

thread_local! {
    static BLOOD_THREAD_INIT: Cell<bool> = const { Cell::new(false) };
    static BLOOD_THREAD_DROP: std::cell::RefCell<Option<ThreadGuard>> = const { std::cell::RefCell::new(None) };
}

fn ensure_blood_thread() {
    BLOOD_THREAD_INIT.with(|init| {
        if !init.get() {
            // SAFETY: called once per OS thread before invoking any Pure Blood export.
            let rc = unsafe { blood_thread_enter() };
            assert_eq!(rc, 0, "blood_thread_enter failed with {rc}");
            BLOOD_THREAD_DROP.with(|slot| *slot.borrow_mut() = Some(ThreadGuard));
            init.set(true);
        }
    });
}

fn check_no_trap(op: &str) {
    // SAFETY: reads thread-local trap slot populated by Pure Blood runtime.
    let code = unsafe { blood_last_trap_code() };
    if code != 0 {
        let msg = unsafe {
            let ptr = blood_last_trap_msg();
            if ptr.is_null() {
                "unknown blood trap"
            } else {
                CStr::from_ptr(ptr).to_str().unwrap_or("non-utf8 trap")
            }
        };
        panic!("Pure Blood FFI trap in {op} (code {code}): {msg}");
    }
}

pub fn compute_reality(input: RealityInputC) -> RealityResultC {
    ensure_blood_thread();
    // SAFETY: `input` is a valid non-null pointer to `RealityInputC` for the duration of the call.
    let out = unsafe { save_land_compute_reality(&input) };
    check_no_trap("save_land_compute_reality");
    out
}

pub fn compute_reality_json(raw_json: &str) -> Result<RealityResultC, i32> {
    ensure_blood_thread();
    let bytes = raw_json.as_bytes();
    let mut out = RealityResultC::default();
    // SAFETY: `bytes` is read-only and disjoint from `&mut out`.
    let rc = unsafe { save_land_compute_reality_json(bytes.as_ptr(), bytes.len(), &mut out) };
    check_no_trap("save_land_compute_reality_json");
    if rc == 0 { Ok(out) } else { Err(rc) }
}

pub fn split_treasury(
    gross_atoms: u64,
    reforestation_pct: u64,
    dev_ops_pct: u64,
    direct_rewild: bool,
) -> TreasurySplitC {
    ensure_blood_thread();
    // SAFETY: scalar C-ABI call with initialized Blood runtime thread.
    let out = unsafe {
        save_land_split_treasury(
            gross_atoms,
            reforestation_pct,
            dev_ops_pct,
            u8::from(direct_rewild),
        )
    };
    check_no_trap("save_land_split_treasury");
    out
}

pub fn quote_claim(
    owned_count: u64,
    watershed_owned: u64,
    expansion_multiplier: f64,
) -> ClaimQuoteC {
    ensure_blood_thread();
    // SAFETY: scalar C-ABI call.
    let out = unsafe { save_land_quote_claim(owned_count, watershed_owned, expansion_multiplier) };
    check_no_trap("save_land_quote_claim");
    out
}

pub fn compute_erosion(
    current_health: u64,
    in_corridor: bool,
    shielded: bool,
    erosion_multiplier: f64,
) -> ErosionOutcomeC {
    ensure_blood_thread();
    // SAFETY: scalar C-ABI call.
    let out = unsafe {
        save_land_compute_erosion(
            current_health,
            u8::from(in_corridor),
            u8::from(shielded),
            erosion_multiplier,
        )
    };
    check_no_trap("save_land_compute_erosion");
    out
}

pub fn evaluate_tier(
    current_tier: u8,
    canopy_xp: u64,
    support_count: u64,
    corridor_neighbors: u64,
    watershed_guardians: u64,
    guardian_relief_count: u64,
) -> TierProgressC {
    ensure_blood_thread();
    // SAFETY: scalar C-ABI call.
    let out = unsafe {
        save_land_evaluate_tier(
            current_tier,
            canopy_xp,
            support_count,
            corridor_neighbors,
            watershed_guardians,
            guardian_relief_count,
        )
    };
    check_no_trap("save_land_evaluate_tier");
    out
}

pub fn classify_biome(lat: f64, lng: f64, elevation_m: i32) -> u8 {
    ensure_blood_thread();
    // SAFETY: scalar C-ABI call.
    let code = unsafe { save_land_classify_biome(lat, lng, elevation_m) };
    check_no_trap("save_land_classify_biome");
    code
}

pub fn compute_harvest(input: HarvestInputC) -> HarvestYieldC {
    ensure_blood_thread();
    // SAFETY: `input` is a valid non-null pointer for the duration of the call.
    let out = unsafe { save_land_compute_harvest(&input) };
    check_no_trap("save_land_compute_harvest");
    out
}

/// Exposed for Pure Blood C-ABI recipe parity testing and future workshop v2 alignment.
#[cfg_attr(not(test), allow(dead_code))]
pub fn can_craft(recipe_code: u8, have_a: u64, have_b: u64) -> bool {
    ensure_blood_thread();
    // SAFETY: scalar C-ABI call.
    let ok = unsafe { save_land_can_craft(recipe_code, have_a, have_b) };
    check_no_trap("save_land_can_craft");
    ok != 0
}

pub fn biome_label(code: u8) -> &'static str {
    match code {
        0 => "Tropical Agroforest",
        1 => "Coastal Mangrove Blue-Carbon",
        2 => "Mediterranean Cork & Olive",
        3 => "Temperate Broadleaf Commons",
        4 => "Boreal Taiga Sanctuary",
        5 => "Dryland Agroforestry Oasis",
        _ => "Alpine Montane Watershed",
    }
}

pub fn native_species_code_for_biome(biome_code: u8) -> u8 {
    match biome_code {
        0 => 4, // CacaoBamboo
        1 => 3, // Mangrove
        2 => 2, // CorkOak
        3 => 0, // Oak
        4 => 1, // Maple
        5 => 5, // AcaciaArgan
        _ => 6, // AlpineCedar
    }
}

pub fn produce_label(code: u8) -> &'static str {
    match code {
        0 => "Shade Cacao",
        1 => "Giant Bamboo",
        2 => "Mangrove Honey",
        3 => "Heirloom Seeds",
        4 => "Cork Bark",
        5 => "Wildflower Wax",
        6 => "Shiitake Fungi",
        7 => "Maple Sap",
        8 => "Cedar Resin",
        9 => "Argan Nuts",
        _ => "Biochar Carbon",
    }
}

pub fn reality_status_label(code: u8) -> &'static str {
    match code {
        0 => "In Harmony with Real Earth",
        1 => "Reality Strain — Approaching Limit",
        2 => "Deforestation Surge — Outpacing Reality",
        _ => "Planetary Redline — Real Reforestation Needed",
    }
}
