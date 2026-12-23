use serde::{Deserialize, Serialize};

static ZH_CN_TOML: &str = include_str!("../../i18n/zh-CN.toml");
static EN_US_TOML: &str = include_str!("../../i18n/en-US.toml");
static CHANGELOG_ZH_CN: &str = include_str!("../../CHANGELOG.zh-CN.md");
static CHANGELOG_EN_US: &str = include_str!("../../CHANGELOG.en-US.md");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    ZhCn,
    EnUs,
}

impl Default for Language {
    fn default() -> Self {
        Self::ZhCn
    }
}

impl Language {
    pub fn display_name(self) -> &'static str {
        match self {
            Language::ZhCn => "简体中文",
            Language::EnUs => "English",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct I18n {
    pub app_title: String,
    pub nav_monitor: String,
    pub nav_cores: String,
    pub nav_curve: String,
    pub nav_settings: String,

    pub sec_cores_overview: String,
    pub lbl_core_spread: String,
    pub lbl_core_median: String,
    pub lbl_core_est: String,
    pub tip_core_est: String,
    pub sec_cores_envelope: String,
    pub lbl_envelope_legend: String,
    pub sec_cores_heatmap: String,
    pub sec_cores_bars: String,
    pub tab_cores_heatmap: String,
    pub tab_cores_bars: String,
    pub btn_hm_abs: String,
    pub btn_hm_delta: String,
    pub btn_sort_core: String,
    pub btn_sort_temp: String,
    pub lbl_core_click_hint: String,

    pub badge_failsafe: String,
    pub badge_fw_silent: String,
    pub badge_fw_balanced: String,
    pub badge_fw_turbo: String,
    pub badge_manual: String,
    pub badge_curve: String,
    pub badge_dynamic: String,

    pub stat_min: String,
    pub stat_avg: String,
    pub stat_max: String,
    pub sec_temp_trend: String,
    pub btn_clear: String,
    pub sec_op_mode: String,
    pub mode_firmware: String,
    pub mode_manual: String,
    pub mode_curve: String,
    pub mode_dynamic: String,
    pub lbl_dyn_node: String,
    pub lbl_dyn_profile: String,
    pub lbl_dyn_saturated: String,
    pub node_idle: String,
    pub node_burst: String,
    pub node_cpu_sust: String,
    pub node_gpu_dom: String,
    pub node_dual: String,
    pub node_cooldown: String,
    pub node_emergency: String,
    pub preset_silent: String,
    pub preset_balanced: String,
    pub preset_turbo: String,
    pub lbl_cpu_fan: String,
    pub lbl_gpu_fan: String,
    pub chk_sync: String,
    pub lbl_quick_presets: String,
    pub lbl_ref_temp: String,
    pub lbl_target_pwm: String,
    pub btn_edit_curve: String,
    pub lbl_curve_schemes: String,
    pub scheme_quiet: String,
    pub scheme_balanced: String,
    pub scheme_aggressive: String,

    pub sec_fan_curve: String,
    pub tab_curve_edit: String,
    pub tab_curve_smart: String,
    pub tab_curve_cpu: String,
    pub tab_curve_gpu: String,
    pub btn_curve_active: String,

    pub sec_smart_calib: String,
    pub sec_smart_learn: String,
    pub sec_smart_search: String,
    pub btn_start_calib: String,
    pub btn_cancel_calib: String,
    pub btn_reset_learn: String,
    pub btn_run_search: String,
    pub btn_apply_opt: String,
    pub lbl_calib_uncalibrated: String,
    pub lbl_calib_running: String,
    pub lbl_opt_goal: String,
    pub goal_silent: String,
    pub goal_balanced: String,
    pub goal_cool: String,
    pub lbl_score_quiet: String,
    pub lbl_score_cool: String,
    pub lbl_legend_cur: String,
    pub lbl_legend_rec: String,
    pub toast_opt_applied: String,
    pub btn_curve_enable: String,
    pub sec_node_params: String,
    pub btn_add_node: String,
    pub col_node: String,
    pub col_temp: String,
    pub col_speed: String,
    pub col_action: String,
    pub btn_delete: String,

    pub tab_appearance: String,
    pub tab_curve_safety: String,
    pub tab_hardware: String,
    pub tab_config_diag: String,
    pub tab_about: String,

    pub sec_appearance_chart: String,
    pub lbl_language: String,
    pub lbl_theme: String,
    pub theme_system: String,
    pub theme_light: String,
    pub theme_dark: String,
    pub lbl_poll_interval: String,
    pub lbl_history_len: String,
    pub lbl_line_width: String,
    pub lbl_chart_opts: String,
    pub chk_grid: String,
    pub chk_crosshair: String,
    pub chk_area_fill: String,
    pub lbl_y_range: String,
    pub chk_auto: String,
    pub lbl_lower: String,
    pub lbl_upper: String,
    pub lbl_layout_density: String,
    pub chk_compact: String,
    pub chk_rpm_bars: String,

    pub sec_curve_safety: String,
    pub lbl_fan_channel_mode: String,
    pub scheme_linked: String,
    pub scheme_separate: String,
    pub tip_fan_channel_mode: String,
    pub lbl_temp_source: String,
    pub src_max: String,
    pub src_cpu: String,
    pub src_gpu: String,
    pub lbl_smooth_win: String,
    pub unit_samples: String,
    pub lbl_hysteresis: String,
    pub lbl_ramp_up: String,
    pub lbl_ramp_down: String,
    pub unit_pct_tick: String,
    pub lbl_deadband: String,
    pub lbl_pwm_range: String,
    pub lbl_failsafe: String,
    pub chk_force_full: String,
    pub lbl_threshold: String,
    pub lbl_exit_restore: String,
    pub chk_restore_ec: String,

    pub tip_temp_source: String,
    pub tip_smooth_win: String,
    pub tip_hysteresis: String,
    pub tip_ramp_up: String,
    pub tip_ramp_down: String,
    pub tip_deadband: String,
    pub tip_pwm_range: String,
    pub tip_failsafe: String,
    pub tip_exit_restore: String,

    pub sec_hardware: String,
    pub lbl_gpu_source: String,
    pub chk_nvml: String,
    pub lbl_cpu_idx: String,
    pub lbl_gpu_idx: String,
    pub lbl_max_rpm: String,
    pub lbl_privilege: String,
    pub chk_auto_elevate: String,
    pub lbl_autostart: String,
    pub chk_autostart: String,
    pub tip_autostart: String,
    pub lbl_close_action: String,
    pub close_ask: String,
    pub close_minimize: String,
    pub close_exit: String,
    pub tip_close_action: String,

    pub dlg_close_title: String,
    pub dlg_close_msg: String,
    pub dlg_dont_ask: String,
    pub dlg_btn_minimize: String,
    pub dlg_btn_exit: String,
    pub dlg_btn_cancel: String,
    pub tray_show_gui: String,
    pub tray_exit: String,

    pub tip_gpu_source: String,
    pub tip_cpu_idx: String,
    pub tip_gpu_idx: String,
    pub tip_max_rpm: String,
    pub tip_privilege: String,

    pub sec_config_diag: String,
    pub diag_priv: String,
    pub diag_mock: String,
    pub diag_system: String,
    pub diag_user: String,
    pub diag_ok: String,
    pub diag_na: String,
    pub lbl_config_file: String,
    pub btn_save_cfg: String,
    pub btn_reload_cfg: String,
    pub btn_reset_cfg: String,
    pub btn_export_logs: String,
    pub btn_copy_logs: String,
    pub btn_clear_logs: String,
    pub lbl_runtime_logs: String,
    pub lbl_no_logs: String,

    pub toast_saved: String,
    pub toast_reloaded: String,
    pub toast_exported: String,
    pub toast_copied: String,
    pub toast_save_failed: String,
    pub toast_export_failed: String,

    pub sec_about: String,
    pub lbl_version: String,
    pub lbl_build_date: String,
    pub lbl_author: String,
    pub lbl_toolchain: String,
    pub lbl_changelog: String,
    pub lbl_software_update: String,
    pub chk_auto_update: String,
    pub tip_auto_update: String,
    pub btn_check_update: String,
    pub btn_update_now: String,
    pub btn_restart_update: String,
    pub upd_checking: String,
    pub upd_up_to_date: String,
    pub upd_available: String,
    pub upd_downloading: String,
    pub upd_staged_ready: String,
    pub upd_failed: String,
}

impl I18n {
    pub fn load(lang: Language) -> Self {
        let src = match lang {
            Language::ZhCn => ZH_CN_TOML,
            Language::EnUs => EN_US_TOML,
        };
        toml::from_str(src).expect("Embedded i18n TOML must be valid")
    }

    pub fn changelog(lang: Language) -> &'static str {
        match lang {
            Language::ZhCn => CHANGELOG_ZH_CN,
            Language::EnUs => CHANGELOG_EN_US,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_i18n_files_parse_cleanly() {
        let zh = I18n::load(Language::ZhCn);
        let en = I18n::load(Language::EnUs);
        assert_eq!(zh.nav_monitor, "监控");
        assert_eq!(en.nav_monitor, "Monitor");
    }
}
