//! The console profile the launcher asks for over the Series X: the detail of
//! the PlayStation 5 Pro's. Only where the player's own choice (F10, the
//! settings file) and the environment say nothing; the file is not touched.
//!
//! Adapted from another port of the same code, GPL-3.

/// The options of the PlayStation 5 Pro profile and their values.
const PS5_PRO: [(&str, &str); 47] = [
    ("bvh_quality", "ultra"),
    ("rt_directional_shadows", "low"),
    ("rt_lod_light_shadows", "on"),
    ("rt_dynamic_shadows", "on"),
    ("global_illumination_quality", "high"),
    ("reflection_quality", "high"),
    ("mirror_quality", "high"),
    ("directional_shadow_quality", "high"),
    ("local_shadow_quality", "high"),
    ("shadow_soft_shadows", "high"),
    ("directional_screen_space_shadow_quality", "2"),
    ("lighting_quality", "high"),
    ("particle_quality", "high"),
    ("subsurface_scatter_quality", "high"),
    ("tessellation", "high"),
    ("texture_quality", "high"),
    ("volumetrics_quality", "medium"),
    ("water_quality", "high"),
    ("async_compute_enabled", "on"),
    ("damage_models_enabled", "on"),
    ("decal_quality", "high"),
    ("decoration_resolution_shift", "0"),
    ("deepsurface_quality", "high"),
    ("fur_display_quality", "high"),
    ("hair_gpu_memory_budget", "high"),
    ("hair_simulation_quality", "high"),
    ("texture_streaming_quality", "medium"),
    ("ped_max_texture_quality", "high"),
    ("ped_prop_max_texture_quality", "high"),
    ("pom_quality", "high"),
    ("shadow_alpha_shadow_quality", "high"),
    ("shadow_alpha_tinted_shadows", "on"),
    ("shadow_grass_shadows", "high"),
    ("shadow_long_shadows", "on"),
    ("shadow_particle_shadows", "on"),
    ("tree_tessellation_enabled", "off"),
    ("vehicle_max_texture_quality", "ultra"),
    ("vehicle_hd_count", "2"),
    ("volumetrics_lighting_quality", "medium"),
    ("volumetrics_raymarch_resolution_unclamped", "on"),
    ("water_lighting_quality", "high"),
    ("water_simulation_quality", "high"),
    ("water_surface_wave_sim_quality", "high"),
    ("weapon_max_texture_quality", "medium"),
    ("map_msaa", "on"),
    ("vrs_enabled", "on"),
    ("timecycle_quality", "medium"),
];

/// The profile's value for `key` in this run, if one was asked for
/// (`ROCKSTCHE_CONSOLE_PROFILE=ps5-pro`).
pub(super) fn value(key: &str) -> Option<&'static str> {
    static PRO: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let pro = *PRO.get_or_init(|| {
        std::env::var("ROCKSTCHE_CONSOLE_PROFILE").is_ok_and(|v| v.trim().eq_ignore_ascii_case("ps5-pro"))
    });
    if pro { of_pro(key) } else { None }
}

fn of_pro(key: &str) -> Option<&'static str> {
    PS5_PRO.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_value_of_the_profile_is_one_its_option_takes_in_the_title_s_block() {
        for (key, value) in PS5_PRO {
            let def = super::super::SETTINGS.iter().find(|s| s.key == key).unwrap_or_else(|| panic!("no option {key}"));
            assert!(def.target.in_block(), "{key}");
            assert!(matches!(super::super::parse(def, value), Some(Some(_))), "{key}={value}");
            assert_eq!(of_pro(key), Some(value), "{key} twice");
        }
        assert_eq!(of_pro("resolution"), None);
    }
}
