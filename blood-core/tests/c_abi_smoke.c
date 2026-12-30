#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <string.h>

#include "save_land_core.h"

int main(void) {
    assert(blood_thread_enter() == 0);

    // 1. Live save.land Harmony parity vector
    save_land_core_ffi_RealityInputC input = {
        .wildfire_count = 50,
        .co2_ppm = 432.0,
        .community_trees_30d = 1,
        .community_trees_all_time = 1,
        .v_game_daily = 0.0,
        .buffer_pct = 20,
        .pioneer_floor_daily = 15.0,
        .fao_gross_loss_mha = 10.9,
        .fao_expansion_mha = 6.78,
    };
    save_land_core_ffi_RealityResultC res = save_land_compute_reality(&input);
    assert(blood_last_trap_code() == 0);
    assert(res.status_code == 0);
    assert(fabs(res.b_real_daily - 12.46) < 1e-9);
    assert(fabs(res.allowed_daily_rate - 14.95) < 1e-9);
    assert(fabs(res.erosion_multiplier - 1.0) < 1e-9);

    // 2. JSON wire decode across C-ABI slice boundary
    const char *json =
        "{\"dayKey\":\"2026-12-30\",\"faoGrossLossMha\":10.9,\"faoExpansionMha\":6.78,"
        "\"wildfireCount\":50,\"co2Ppm\":432.0,\"communityTrees30d\":1,"
        "\"communityTreesAllTime\":1,\"pioneerFloorDaily\":15.0,\"vGameDaily\":36.0,\"bufferPct\":20}";
    save_land_core_ffi_RealityResultC json_out = {0};
    int32_t rc = save_land_compute_reality_json((const uint8_t *)json, strlen(json), &json_out);
    assert(blood_last_trap_code() == 0);
    assert(rc == 0);
    assert(json_out.status_code == 3); // Redline
    assert(json_out.erosion_multiplier <= 3.0 && json_out.erosion_multiplier > 2.5);
    assert(json_out.trees_needed_for_harmony > 0);

    // 3. 50 / 45 / 5 exact atom split
    save_land_core_ffi_TreasurySplitC split = save_land_split_treasury(105000000ULL, 50, 5, 0);
    assert(blood_last_trap_code() == 0);
    assert(split.reforestation_atoms == 52500000ULL);
    assert(split.guardians_atoms == 47250000ULL);
    assert(split.dev_ops_atoms == 5250000ULL);

    // 4. Anti-dominance quote + corridor erosion defense
    save_land_core_ffi_ClaimQuoteC quote = save_land_quote_claim(3, 1, 2.0);
    assert(blood_last_trap_code() == 0);
    assert(quote.base_cost_points == 156);
    assert(quote.tethered_cost_points == 312);
    assert(quote.watershed_allowed == 1);

    save_land_core_ffi_ErosionOutcomeC lone = save_land_compute_erosion(80, 0, 0, 2.0);
    save_land_core_ffi_ErosionOutcomeC corr = save_land_compute_erosion(80, 1, 0, 2.0);
    assert(blood_last_trap_code() == 0);
    assert(lone.effective_hp_loss == 24);
    assert(corr.effective_hp_loss == 14);

    // 5. Cooperative tier gate + biome + harvest + craft
    save_land_core_ffi_TierProgressC tier = save_land_evaluate_tier(2, 200, 0, 0, 1, 0);
    assert(tier.ready_to_upgrade == 0 && tier.needs_neighbor_support == 1);
    assert(save_land_classify_biome(10.823, 106.6296, 12) == 1); // CoastalMangrove
    assert(save_land_can_craft(0, 2, 2) == 1);
    assert(save_land_can_craft(0, 1, 2) == 0);

    save_land_core_ffi_HarvestInputC h_in = {
        .biome_code = 2,   // Mediterranean
        .species_code = 2, // CorkOak (native)
        .weather_code = 4, // HeatwaveStress
        .canopy_tier = 3,
        .understory_code = 0,
        .floor_code = 0,
        .weather_growth_mult = 0.70,
        .corridor_neighbors = 2,
        .health = 95,
        .minutes_since_harvest = 360,
    };
    save_land_core_ffi_HarvestYieldC h_out = save_land_compute_harvest(&h_in);
    assert(blood_last_trap_code() == 0);
    assert(h_out.is_native_synergy == 1);
    assert(fabs(h_out.effective_weather_mult - 1.15) < 1e-9);
    assert(h_out.total_units > 0 && h_out.total_units <= h_out.max_stored_units);

    blood_thread_leave();
    printf("c_abi_smoke: OK (all 9 Pure Blood exports verified, traps=0)\n");
    return 0;
}
