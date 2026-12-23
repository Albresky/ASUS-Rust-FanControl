use std::collections::VecDeque;
use std::path::Path;

use crate::config::{AppConfig, CloseAction, TempSource, ThemeMode};
use crate::core::telemetry::TelemetrySnapshot;
use crate::core::updater::{ReleaseInfo, StagedUpdateMeta, UpdateState};
use crate::i18n::{I18n, Language};
use crate::ui::canvas::{RectF, TextAlign, UiCtx};
use crate::ui::theme::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    AppearanceChart,
    CurveSafety,
    HardwareSystem,
    ConfigDiag,
    About,
}

impl SettingsTab {
    pub fn label<'a>(self, tr: &'a I18n) -> &'a str {
        match self {
            SettingsTab::AppearanceChart => &tr.tab_appearance,
            SettingsTab::CurveSafety => &tr.tab_curve_safety,
            SettingsTab::HardwareSystem => &tr.tab_hardware,
            SettingsTab::ConfigDiag => &tr.tab_config_diag,
            SettingsTab::About => &tr.tab_about,
        }
    }
}

pub enum SettingsAction {
    None,
    ConfigChanged { force_curve: bool },
    SaveNow,
    ReloadFromDisk,
    ResetDefaults,
    CopyLogs,
    ExportLogs,
    ClearLogs,
    ToggleAutoStart(bool),
    OpenUrl(&'static str),
    CheckForUpdate,
    DownloadUpdateNow(ReleaseInfo),
    ApplyStagedNow(StagedUpdateMeta),
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings_view(
    ui: &mut UiCtx<'_>,
    area: RectF,
    active_tab: &mut SettingsTab,
    cfg: &mut AppConfig,
    config_path: &Path,
    snap: &TelemetrySnapshot,
    update_state: &UpdateState,
    logs: &VecDeque<String>,
    log_scroll: &mut usize,
    log_sel: &mut Option<(usize, usize)>,
    about_scroll: &mut usize,
    tr: &I18n,
) -> SettingsAction {
    let mut action = SettingsAction::None;

    // Sub-tab bar
    let tabs = [
        SettingsTab::AppearanceChart,
        SettingsTab::CurveSafety,
        SettingsTab::HardwareSystem,
        SettingsTab::ConfigDiag,
        SettingsTab::About,
    ];
    let tab_w = 100.0;
    for (i, tab) in tabs.iter().enumerate() {
        let rect = RectF::new(area.x + (tab_w + 4.0) * i as f32, area.y, tab_w, 28.0);
        if ui.underline_tab(rect, tab.label(tr), *active_tab == *tab) {
            *active_tab = *tab;
        }
    }

    let panel_r = RectF::new(area.x, area.y + 38.0, area.w, (area.h - 38.0).max(260.0));
    ui.panel(panel_r);
    let inner = panel_r.inset(16.0);

    let lbl_w = 104.0;
    let help_cx = inner.x + lbl_w + 10.0;
    let ctrl_x = inner.x + lbl_w + 30.0;
    let slider_w = 232.0;
    let val_x = ctrl_x + slider_w + 12.0;

    match *active_tab {
        SettingsTab::AppearanceChart => {
            let mut changed = false;
            ui.draw_section_heading(inner.x, inner.y, &tr.sec_appearance_chart);
            let mut y = inner.y + 30.0;

            // Language selector
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_language, 9, false, ui.pal.text_secondary, TextAlign::Left);
            for (i, lang) in [Language::ZhCn, Language::EnUs].iter().enumerate() {
                let br = RectF::new(ctrl_x + i as f32 * 88.0, y, 82.0, 24.0);
                if ui.button(br, lang.display_name(), cfg.ui.language == *lang, None) && cfg.ui.language != *lang {
                    cfg.ui.language = *lang;
                    changed = true;
                }
            }
            y += 32.0;

            // Theme Mode
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_theme, 9, false, ui.pal.text_secondary, TextAlign::Left);
            let theme_items = [
                (ThemeMode::System, tr.theme_system.as_str()),
                (ThemeMode::Light, tr.theme_light.as_str()),
                (ThemeMode::Dark, tr.theme_dark.as_str()),
            ];
            for (i, (mode, label)) in theme_items.iter().enumerate() {
                let br = RectF::new(ctrl_x + i as f32 * 82.0, y, 76.0, 24.0);
                if ui.button(br, label, cfg.ui.theme == *mode, None) && cfg.ui.theme != *mode {
                    cfg.ui.theme = *mode;
                    changed = true;
                }
            }
            y += 32.0;

            // Polling interval
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_poll_interval, 9, false, ui.pal.text_secondary, TextAlign::Left);
            let mut poll = cfg.acquisition.polling_interval_ms as f64;
            if ui.slider_f64(201, RectF::new(ctrl_x, y, slider_w, 24.0), &mut poll, 200.0, 2000.0, 50.0) {
                cfg.acquisition.polling_interval_ms = poll.round() as u64;
                changed = true;
            }
            ui.text(RectF::new(val_x, y, 70.0, 24.0), &format!("{} ms", cfg.acquisition.polling_interval_ms), 9, false, ui.pal.text_primary, TextAlign::Left);
            y += 32.0;

            // History duration
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_history_len, 9, false, ui.pal.text_secondary, TextAlign::Left);
            let mut hist = cfg.acquisition.history_seconds as f64;
            if ui.slider_f64(202, RectF::new(ctrl_x, y, slider_w, 24.0), &mut hist, 30.0, 600.0, 30.0) {
                cfg.acquisition.history_seconds = hist.round() as u32;
                changed = true;
            }
            ui.text(RectF::new(val_x, y, 70.0, 24.0), &format!("{} s", cfg.acquisition.history_seconds), 9, false, ui.pal.text_primary, TextAlign::Left);
            y += 32.0;

            // Line width
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_line_width, 9, false, ui.pal.text_secondary, TextAlign::Left);
            let mut lw = cfg.chart.line_width as f64;
            if ui.slider_f64(203, RectF::new(ctrl_x, y, slider_w, 24.0), &mut lw, 0.8, 2.5, 0.1) {
                cfg.chart.line_width = lw as f32;
                changed = true;
            }
            ui.text(RectF::new(val_x, y, 70.0, 24.0), &format!("{:.1} px", cfg.chart.line_width), 9, false, ui.pal.text_primary, TextAlign::Left);
            y += 32.0;

            // Chart toggles
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_chart_opts, 9, false, ui.pal.text_secondary, TextAlign::Left);
            if ui.checkbox(RectF::new(ctrl_x, y, 90.0, 24.0), &tr.chk_grid, &mut cfg.chart.show_grid) {
                changed = true;
            }
            if ui.checkbox(RectF::new(ctrl_x + 96.0, y, 96.0, 24.0), &tr.chk_crosshair, &mut cfg.chart.show_crosshair) {
                changed = true;
            }
            if ui.checkbox(RectF::new(ctrl_x + 198.0, y, 96.0, 24.0), &tr.chk_area_fill, &mut cfg.chart.show_area_fill) {
                changed = true;
            }
            y += 32.0;

            // Y axis range
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_y_range, 9, false, ui.pal.text_secondary, TextAlign::Left);
            if ui.checkbox(RectF::new(ctrl_x, y, 64.0, 24.0), &tr.chk_auto, &mut cfg.chart.y_axis_auto) {
                changed = true;
            }
            if !cfg.chart.y_axis_auto {
                let mut ymin = cfg.chart.y_min_temp.round() as u8;
                let mut ymax = cfg.chart.y_max_temp.round() as u8;
                ui.text(RectF::new(ctrl_x + 70.0, y, 32.0, 24.0), &tr.lbl_lower, 9, false, ui.pal.text_muted, TextAlign::Left);
                if ui.stepper_u8(RectF::new(ctrl_x + 104.0, y, 96.0, 24.0), &mut ymin, 0, 70, 5, "°") {
                    cfg.chart.y_min_temp = ymin as f32;
                    changed = true;
                }
                ui.text(RectF::new(ctrl_x + 210.0, y, 32.0, 24.0), &tr.lbl_upper, 9, false, ui.pal.text_muted, TextAlign::Left);
                if ui.stepper_u8(RectF::new(ctrl_x + 244.0, y, 96.0, 24.0), &mut ymax, 60, 120, 5, "°") {
                    cfg.chart.y_max_temp = ymax as f32;
                    changed = true;
                }
            }
            y += 32.0;

            // Layout density
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_layout_density, 9, false, ui.pal.text_secondary, TextAlign::Left);
            if ui.checkbox(RectF::new(ctrl_x, y, 92.0, 24.0), &tr.chk_compact, &mut cfg.ui.compact_mode) {
                changed = true;
            }
            if ui.checkbox(RectF::new(ctrl_x + 98.0, y, 106.0, 24.0), &tr.chk_rpm_bars, &mut cfg.ui.show_rpm_bars) {
                changed = true;
            }

            if changed {
                action = SettingsAction::ConfigChanged { force_curve: false };
            }
        }
        SettingsTab::CurveSafety => {
            let mut changed = false;
            ui.draw_section_heading(inner.x, inner.y, &tr.sec_curve_safety);
            let mut y = inner.y + 28.0;

            // Control Scheme: Scheme 1 (CPU+GPU Linked) vs Scheme 2 (CPU/GPU Independent)
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_fan_channel_mode, 9, false, ui.pal.text_secondary, TextAlign::Left);
            ui.help_icon(help_cx, y + 12.0, &tr.tip_fan_channel_mode);
            if ui.button(RectF::new(ctrl_x, y, 126.0, 24.0), &tr.scheme_linked, !cfg.curve.separate_cpu_gpu, None)
                && cfg.curve.separate_cpu_gpu
            {
                cfg.curve.separate_cpu_gpu = false;
                changed = true;
            }
            if ui.button(RectF::new(ctrl_x + 132.0, y, 134.0, 24.0), &tr.scheme_separate, cfg.curve.separate_cpu_gpu, None)
                && !cfg.curve.separate_cpu_gpu
            {
                cfg.curve.separate_cpu_gpu = true;
                changed = true;
            }
            y += 30.0;

            // Temp source + ? (only needed in Linked scheme)
            if !cfg.curve.separate_cpu_gpu {
                ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_temp_source, 9, false, ui.pal.text_secondary, TextAlign::Left);
                ui.help_icon(help_cx, y + 12.0, &tr.tip_temp_source);
                let sources = [
                    (TempSource::MaxCpuGpu, tr.src_max.as_str(), 126.0),
                    (TempSource::CpuOnly, tr.src_cpu.as_str(), 78.0),
                    (TempSource::GpuOnly, tr.src_gpu.as_str(), 78.0),
                ];
                let mut sx = ctrl_x;
                for (src, lbl, w) in sources {
                    if ui.button(RectF::new(sx, y, w, 24.0), lbl, cfg.curve.temp_source == src, None) {
                        cfg.curve.temp_source = src;
                        changed = true;
                    }
                    sx += w + 6.0;
                }
                y += 30.0;
            }

            // Smooth window + ?
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_smooth_win, 9, false, ui.pal.text_secondary, TextAlign::Left);
            ui.help_icon(help_cx, y + 12.0, &tr.tip_smooth_win);
            let mut sw = cfg.curve.smooth_window as f64;
            if ui.slider_f64(211, RectF::new(ctrl_x, y, slider_w, 24.0), &mut sw, 1.0, 20.0, 1.0) {
                cfg.curve.smooth_window = sw.round() as usize;
                changed = true;
            }
            ui.text(RectF::new(val_x, y, 90.0, 24.0), &format!("{} {}", cfg.curve.smooth_window, tr.unit_samples), 9, false, ui.pal.text_primary, TextAlign::Left);
            y += 32.0;

            // Hysteresis + ?
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_hysteresis, 9, false, ui.pal.text_secondary, TextAlign::Left);
            ui.help_icon(help_cx, y + 12.0, &tr.tip_hysteresis);
            let mut hyst = cfg.curve.hysteresis_down_c;
            if ui.slider_f64(212, RectF::new(ctrl_x, y, slider_w, 24.0), &mut hyst, 0.0, 10.0, 0.5) {
                cfg.curve.hysteresis_down_c = hyst;
                changed = true;
            }
            ui.text(RectF::new(val_x, y, 80.0, 24.0), &format!("{:.1} °C", cfg.curve.hysteresis_down_c), 9, false, ui.pal.text_primary, TextAlign::Left);
            y += 32.0;

            // Ramp up + ?
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_ramp_up, 9, false, ui.pal.text_secondary, TextAlign::Left);
            ui.help_icon(help_cx, y + 12.0, &tr.tip_ramp_up);
            let mut up = cfg.curve.max_step_up_pct;
            if ui.slider_f64(213, RectF::new(ctrl_x, y, slider_w, 24.0), &mut up, 1.0, 25.0, 1.0) {
                cfg.curve.max_step_up_pct = up;
                changed = true;
            }
            ui.text(RectF::new(val_x, y, 90.0, 24.0), &format!("{:.0}{}", cfg.curve.max_step_up_pct, tr.unit_pct_tick), 9, false, ui.pal.text_primary, TextAlign::Left);
            y += 32.0;

            // Ramp down + ?
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_ramp_down, 9, false, ui.pal.text_secondary, TextAlign::Left);
            ui.help_icon(help_cx, y + 12.0, &tr.tip_ramp_down);
            let mut dn = cfg.curve.max_step_down_pct;
            if ui.slider_f64(214, RectF::new(ctrl_x, y, slider_w, 24.0), &mut dn, 1.0, 25.0, 1.0) {
                cfg.curve.max_step_down_pct = dn;
                changed = true;
            }
            ui.text(RectF::new(val_x, y, 90.0, 24.0), &format!("{:.0}{}", cfg.curve.max_step_down_pct, tr.unit_pct_tick), 9, false, ui.pal.text_primary, TextAlign::Left);
            y += 32.0;

            // Write deadband + ?
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_deadband, 9, false, ui.pal.text_secondary, TextAlign::Left);
            ui.help_icon(help_cx, y + 12.0, &tr.tip_deadband);
            let mut db = cfg.curve.write_deadband_pct as f64;
            if ui.slider_f64(215, RectF::new(ctrl_x, y, slider_w, 24.0), &mut db, 1.0, 10.0, 1.0) {
                cfg.curve.write_deadband_pct = db.round() as i32;
                changed = true;
            }
            ui.text(RectF::new(val_x, y, 80.0, 24.0), &format!("{}%", cfg.curve.write_deadband_pct), 9, false, ui.pal.text_primary, TextAlign::Left);
            y += 32.0;

            // PWM clamps + ?
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_pwm_range, 9, false, ui.pal.text_secondary, TextAlign::Left);
            ui.help_icon(help_cx, y + 12.0, &tr.tip_pwm_range);
            ui.text(RectF::new(ctrl_x, y, 32.0, 24.0), &tr.lbl_lower, 9, false, ui.pal.text_muted, TextAlign::Left);
            if ui.stepper_u8(RectF::new(ctrl_x + 34.0, y, 96.0, 24.0), &mut cfg.curve.min_pwm_pct, 0, 50, 2, "%") {
                changed = true;
            }
            ui.text(RectF::new(ctrl_x + 144.0, y, 32.0, 24.0), &tr.lbl_upper, 9, false, ui.pal.text_muted, TextAlign::Left);
            if ui.stepper_u8(RectF::new(ctrl_x + 178.0, y, 96.0, 24.0), &mut cfg.curve.max_pwm_pct, 50, 100, 2, "%") {
                changed = true;
            }
            y += 32.0;

            // Failsafe + ?
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_failsafe, 9, true, ui.pal.crit, TextAlign::Left);
            ui.help_icon(help_cx, y + 12.0, &tr.tip_failsafe);
            if ui.checkbox(RectF::new(ctrl_x, y, 92.0, 24.0), &tr.chk_force_full, &mut cfg.safety.failsafe_enabled) {
                changed = true;
            }
            if cfg.safety.failsafe_enabled {
                ui.text(RectF::new(ctrl_x + 100.0, y, 36.0, 24.0), &tr.lbl_threshold, 9, false, ui.pal.text_muted, TextAlign::Left);
                if ui.stepper_u8(RectF::new(ctrl_x + 138.0, y, 102.0, 24.0), &mut cfg.safety.failsafe_temp_c, 85, 105, 1, " °C") {
                    changed = true;
                }
            }
            y += 32.0;

            // Restore on exit + ?
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_exit_restore, 9, false, ui.pal.text_secondary, TextAlign::Left);
            ui.help_icon(help_cx, y + 12.0, &tr.tip_exit_restore);
            if ui.checkbox(RectF::new(ctrl_x, y, 280.0, 24.0), &tr.chk_restore_ec, &mut cfg.safety.restore_auto_on_exit) {
                changed = true;
            }

            if changed {
                action = SettingsAction::ConfigChanged { force_curve: true };
            }
        }
        SettingsTab::HardwareSystem => {
            let mut changed = false;
            ui.draw_section_heading(inner.x, inner.y, &tr.sec_hardware);
            let mut y = inner.y + 32.0;

            // GPU Temp source + ?
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_gpu_source, 9, false, ui.pal.text_secondary, TextAlign::Left);
            ui.help_icon(help_cx, y + 12.0, &tr.tip_gpu_source);
            if ui.checkbox(RectF::new(ctrl_x, y, 240.0, 24.0), &tr.chk_nvml, &mut cfg.acquisition.prefer_nvml_gpu_temp) {
                changed = true;
            }
            y += 34.0;

            // CPU fan index + ?
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_cpu_idx, 9, false, ui.pal.text_secondary, TextAlign::Left);
            ui.help_icon(help_cx, y + 12.0, &tr.tip_cpu_idx);
            if ui.stepper_u8(RectF::new(ctrl_x, y, 96.0, 24.0), &mut cfg.hardware.cpu_fan_index, 0, 3, 1, "") {
                changed = true;
            }
            y += 34.0;

            // GPU fan index + ?
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_gpu_idx, 9, false, ui.pal.text_secondary, TextAlign::Left);
            ui.help_icon(help_cx, y + 12.0, &tr.tip_gpu_idx);
            if ui.stepper_u8(RectF::new(ctrl_x, y, 96.0, 24.0), &mut cfg.hardware.gpu_fan_index, 0, 3, 1, "") {
                changed = true;
            }
            y += 34.0;

            // Max RPM scale + ?
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_max_rpm, 9, false, ui.pal.text_secondary, TextAlign::Left);
            ui.help_icon(help_cx, y + 12.0, &tr.tip_max_rpm);
            let mut max_rpm = cfg.ui.max_rpm_scale as f64;
            if ui.slider_f64(221, RectF::new(ctrl_x, y, slider_w, 24.0), &mut max_rpm, 3000.0, 8000.0, 200.0) {
                cfg.ui.max_rpm_scale = max_rpm.round() as u32;
                changed = true;
            }
            ui.text(RectF::new(val_x, y, 80.0, 24.0), &format!("{} RPM", cfg.ui.max_rpm_scale), 9, false, ui.pal.text_primary, TextAlign::Left);
            y += 34.0;

            // Privilege + ?
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_privilege, 9, false, ui.pal.text_secondary, TextAlign::Left);
            ui.help_icon(help_cx, y + 12.0, &tr.tip_privilege);
            if ui.checkbox(RectF::new(ctrl_x, y, 280.0, 24.0), &tr.chk_auto_elevate, &mut cfg.hardware.auto_elevate_system) {
                changed = true;
            }
            y += 34.0;

            // Auto-Start + ?
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_autostart, 9, false, ui.pal.text_secondary, TextAlign::Left);
            ui.help_icon(help_cx, y + 12.0, &tr.tip_autostart);
            if ui.checkbox(RectF::new(ctrl_x, y, 310.0, 24.0), &tr.chk_autostart, &mut cfg.hardware.auto_start) {
                action = SettingsAction::ToggleAutoStart(cfg.hardware.auto_start);
            }
            y += 34.0;

            // Close Button Behavior + ?
            ui.text(RectF::new(inner.x, y, lbl_w, 24.0), &tr.lbl_close_action, 9, false, ui.pal.text_secondary, TextAlign::Left);
            ui.help_icon(help_cx, y + 12.0, &tr.tip_close_action);
            let close_opts = [
                (CloseAction::Ask, tr.close_ask.as_str(), 76.0),
                (CloseAction::Minimize, tr.close_minimize.as_str(), 116.0),
                (CloseAction::Exit, tr.close_exit.as_str(), 76.0),
            ];
            let mut cx = ctrl_x;
            for (ca, lbl, bw) in close_opts {
                if ui.button(RectF::new(cx, y, bw, 24.0), lbl, cfg.ui.close_action == ca, None)
                    && cfg.ui.close_action != ca
                {
                    cfg.ui.close_action = ca;
                    changed = true;
                }
                cx += bw + 6.0;
            }

            if changed && matches!(action, SettingsAction::None) {
                action = SettingsAction::ConfigChanged { force_curve: false };
            }
        }
        SettingsTab::ConfigDiag => {
            ui.draw_section_heading(inner.x, inner.y, &tr.sec_config_diag);
            let mut y = inner.y + 30.0;

            // Diagnostics bar
            let diag_r = RectF::new(inner.x, y, inner.w, 34.0);
            ui.fill_rect(diag_r, ui.pal.bg_inset);
            ui.stroke_rect(diag_r, ui.pal.border);

            let priv_info = if snap.mock_mode {
                (tr.diag_mock.as_str(), ui.pal.warn)
            } else if snap.is_system {
                (tr.diag_system.as_str(), ui.pal.ok)
            } else {
                (tr.diag_user.as_str(), ui.pal.warn)
            };
            let items: [(&str, &str, Color); 4] = [
                (&tr.diag_priv, priv_info.0, priv_info.1),
                ("WinIO", if snap.winio_ready { &tr.diag_ok } else { &tr.diag_na }, if snap.winio_ready { ui.pal.ok } else { ui.pal.text_muted }),
                ("ATKACPI", if snap.atk_available { &tr.diag_ok } else { &tr.diag_na }, if snap.atk_available { ui.pal.ok } else { ui.pal.text_muted }),
                ("NVML", if snap.nvml_ready { &tr.diag_ok } else { &tr.diag_na }, if snap.nvml_ready { ui.pal.ok } else { ui.pal.text_muted }),
            ];
            let seg = inner.w / 4.0;
            for (i, (k, v, c)) in items.iter().enumerate() {
                let bx = inner.x + seg * i as f32 + 12.0;
                ui.text(RectF::new(bx, y, 56.0, 34.0), k, 9, false, ui.pal.text_muted, TextAlign::Left);
                ui.text(RectF::new(bx + 56.0, y, seg - 68.0, 34.0), v, 9, true, *c, TextAlign::Left);
            }
            y += 44.0;

            // Config path
            ui.text(RectF::new(inner.x, y, 68.0, 22.0), &tr.lbl_config_file, 9, false, ui.pal.text_muted, TextAlign::Left);
            ui.text(
                RectF::new(inner.x + 72.0, y, inner.w - 72.0, 22.0),
                &config_path.to_string_lossy(),
                9,
                false,
                ui.pal.text_secondary,
                TextAlign::Left,
            );
            y += 30.0;

            // Action buttons (including Copy Logs & Export Logs)
            let mut bx = inner.x;
            for (label, act, bw) in [
                (&tr.btn_save_cfg, 1, 74.0),
                (&tr.btn_reload_cfg, 2, 74.0),
                (&tr.btn_reset_cfg, 3, 74.0),
                (&tr.btn_copy_logs, 4, 78.0),
                (&tr.btn_export_logs, 5, 78.0),
                (&tr.btn_clear_logs, 6, 78.0),
            ] {
                if ui.button(RectF::new(bx, y, bw, 26.0), label, false, None) {
                    action = match act {
                        1 => SettingsAction::SaveNow,
                        2 => SettingsAction::ReloadFromDisk,
                        3 => SettingsAction::ResetDefaults,
                        4 => SettingsAction::CopyLogs,
                        5 => SettingsAction::ExportLogs,
                        _ => SettingsAction::ClearLogs,
                    };
                }
                bx += bw + 6.0;
            }
            y += 38.0;

            // Log viewer (click / drag to select lines, Ctrl+C / Copy button to copy)
            ui.text(RectF::new(inner.x, y, 240.0, 18.0), &tr.lbl_runtime_logs, 9, false, ui.pal.text_muted, TextAlign::Left);
            y += 22.0;
            let log_r = RectF::new(inner.x, y, inner.w, (inner.bottom() - y).max(80.0));
            ui.fill_rect(log_r, ui.pal.bg_inset);
            ui.stroke_rect(log_r, ui.pal.border);

            let line_h = 18.0;
            let visible = ((log_r.h - 10.0) / line_h).floor().max(1.0) as usize;
            let max_scroll = logs.len().saturating_sub(visible);
            if log_r.contains(ui.input.mouse_x, ui.input.mouse_y) && ui.input.wheel_delta.abs() > 0.1 {
                if ui.input.wheel_delta > 0.0 {
                    *log_scroll = (*log_scroll).saturating_add(2).min(max_scroll);
                } else {
                    *log_scroll = (*log_scroll).saturating_sub(2);
                }
            }
            *log_scroll = (*log_scroll).min(max_scroll);

            if logs.is_empty() {
                *log_sel = None;
                ui.text(
                    RectF::new(log_r.x + 8.0, log_r.y + 6.0, log_r.w - 16.0, line_h),
                    &tr.lbl_no_logs,
                    8,
                    false,
                    ui.pal.text_muted,
                    TextAlign::Left,
                );
            } else {
                let end = logs.len().saturating_sub(*log_scroll);
                let start = end.saturating_sub(visible);

                // Click & drag line selection inside log viewport
                let text_area = RectF::new(log_r.x + 2.0, log_r.y + 4.0, log_r.w - 16.0, log_r.h - 8.0);
                if ui.input.clicked && text_area.contains(ui.input.mouse_x, ui.input.mouse_y) {
                    let row = ((ui.input.mouse_y - (log_r.y + 5.0)) / line_h).floor().max(0.0) as usize;
                    let idx = (start + row).min(logs.len().saturating_sub(1));
                    *log_sel = Some((idx, idx));
                    ui.input.active_id = Some(402);
                } else if ui.input.active_id == Some(402) && ui.input.mouse_down {
                    let row = ((ui.input.mouse_y - (log_r.y + 5.0)) / line_h).floor().max(0.0) as usize;
                    let idx = (start + row).min(logs.len().saturating_sub(1));
                    if let Some((anchor, _)) = *log_sel {
                        *log_sel = Some((anchor, idx));
                    }
                }

                let sel_range = log_sel.map(|(a, b)| (a.min(b), a.max(b)));
                let sel_bg = ui.pal.accent.blend_over(
                    ui.pal.bg_inset,
                    if ui.pal.is_dark { 0.25 } else { 0.16 },
                );

                for (row, idx) in (start..end).enumerate() {
                    if let Some(line) = logs.get(idx) {
                        let ry = log_r.y + 5.0 + row as f32 * line_h;
                        let is_sel = sel_range.is_some_and(|(lo, hi)| idx >= lo && idx <= hi);
                        if is_sel {
                            ui.fill_rect(RectF::new(log_r.x + 2.0, ry, log_r.w - 14.0, line_h), sel_bg);
                        }
                        ui.text(
                            RectF::new(log_r.x + 8.0, ry, log_r.w - 22.0, line_h),
                            line,
                            8,
                            false,
                            if is_sel {
                                ui.pal.text_primary
                            } else {
                                ui.pal.text_secondary
                            },
                            TextAlign::Left,
                        );
                    }
                }

                // Subtle vertical scrollbar when logs overflow
                if max_scroll > 0 {
                    let sb_track = RectF::new(log_r.right() - 8.0, log_r.y + 4.0, 4.0, log_r.h - 8.0);
                    let thumb_h = ((visible as f32 / logs.len() as f32) * sb_track.h).clamp(20.0, sb_track.h);
                    let frac_from_top = 1.0 - (*log_scroll as f32 / max_scroll as f32);
                    let thumb_y = sb_track.y + frac_from_top * (sb_track.h - thumb_h);
                    ui.fill_rect(sb_track, ui.pal.bar_track);
                    ui.fill_rect(RectF::new(sb_track.x, thumb_y, sb_track.w, thumb_h), ui.pal.border_strong);
                }
            }
        }
        SettingsTab::About => {
            ui.draw_section_heading(inner.x, inner.y, &tr.sec_about);
            let mut y = inner.y + 30.0;

            // Info card
            let info_r = RectF::new(inner.x, y, inner.w, 122.0);
            ui.fill_rect(info_r, ui.pal.bg_inset);
            ui.stroke_rect(info_r, ui.pal.border);

            let ix = info_r.x + 14.0;
            let vx = ix + 96.0;
            let vw = (info_r.w - 124.0).max(120.0);
            let mut iy = info_r.y + 10.0;

            // Version
            ui.text(RectF::new(ix, iy, 90.0, 24.0), &tr.lbl_version, 9, false, ui.pal.text_muted, TextAlign::Left);
            ui.text(
                RectF::new(vx, iy, vw, 24.0),
                concat!("v", env!("CARGO_PKG_VERSION")),
                9,
                true,
                ui.pal.accent,
                TextAlign::Left,
            );
            iy += 26.0;

            // Build Date
            ui.text(RectF::new(ix, iy, 90.0, 24.0), &tr.lbl_build_date, 9, false, ui.pal.text_muted, TextAlign::Left);
            ui.text(
                RectF::new(vx, iy, vw, 24.0),
                env!("TUF_BUILD_DATE"),
                9,
                false,
                ui.pal.text_primary,
                TextAlign::Left,
            );
            iy += 26.0;

            // Author (Albresky hyperlink + repository hyperlink Albresky/ASUS-Rust-FanControl)
            ui.text(RectF::new(ix, iy, 90.0, 24.0), &tr.lbl_author, 9, false, ui.pal.text_muted, TextAlign::Left);
            let author_txt = "Albresky";
            let author_tw = ui.measure_text_w(author_txt, 9, true);
            let gh_link = RectF::new(vx, iy + 1.0, 22.0 + author_tw + 4.0, 22.0);
            let gh_hov = ui.hovered(gh_link);
            let link_col = if gh_hov {
                ui.pal.accent
            } else {
                ui.pal.accent_secondary
            };
            ui.draw_github_logo(vx + 9.0, iy + 12.0, 7.5, link_col, ui.pal.bg_inset);
            ui.text(
                RectF::new(vx + 22.0, iy, author_tw + 4.0, 24.0),
                author_txt,
                9,
                true,
                link_col,
                TextAlign::Left,
            );
            ui.line(
                vx + 22.0,
                iy + 20.0,
                vx + 22.0 + author_tw,
                iy + 20.0,
                if gh_hov {
                    ui.pal.accent
                } else {
                    link_col.blend_over(ui.pal.bg_inset, 0.45)
                },
            );
            if gh_hov {
                ui.pending_tooltip = Some((
                    gh_link.right() + 6.0,
                    iy,
                    "https://github.com/Albresky".to_string(),
                ));
            }
            if ui.clicked(gh_link) {
                action = SettingsAction::OpenUrl("https://github.com/Albresky");
            }

            // Repository hyperlink next to author (exact measured width, zero truncation)
            let sep_x = gh_link.right() + 4.0;
            ui.text(
                RectF::new(sep_x, iy, 12.0, 24.0),
                "·",
                9,
                false,
                ui.pal.text_muted,
                TextAlign::Center,
            );
            let repo_txt = "Albresky/ASUS-Rust-FanControl";
            let repo_tw = ui.measure_text_w(repo_txt, 9, true);
            let repo_x = sep_x + 16.0;
            let repo_link = RectF::new(repo_x, iy + 1.0, repo_tw + 4.0, 22.0);
            let repo_hov = ui.hovered(repo_link);
            let repo_col = if repo_hov {
                ui.pal.accent
            } else {
                ui.pal.accent_secondary
            };
            ui.text(
                RectF::new(repo_x, iy, repo_tw + 4.0, 24.0),
                repo_txt,
                9,
                true,
                repo_col,
                TextAlign::Left,
            );
            ui.line(
                repo_x,
                iy + 20.0,
                repo_x + repo_tw,
                iy + 20.0,
                if repo_hov {
                    ui.pal.accent
                } else {
                    repo_col.blend_over(ui.pal.bg_inset, 0.45)
                },
            );
            if repo_hov {
                ui.pending_tooltip = Some((
                    repo_link.x,
                    repo_link.bottom() + 4.0,
                    "https://github.com/Albresky/ASUS-Rust-FanControl".to_string(),
                ));
            }
            if ui.clicked(repo_link) {
                action = SettingsAction::OpenUrl("https://github.com/Albresky/ASUS-Rust-FanControl");
            }
            iy += 26.0;

            // Build Toolchain
            ui.text(RectF::new(ix, iy, 90.0, 24.0), &tr.lbl_toolchain, 9, false, ui.pal.text_muted, TextAlign::Left);
            ui.text(
                RectF::new(vx, iy, vw, 24.0),
                env!("TUF_TOOLCHAIN"),
                9,
                false,
                ui.pal.text_secondary,
                TextAlign::Left,
            );

            y += 126.0;

            // Software Update Box (Mode 1: prompt-then-update, Mode 2: auto-stage for next launch)
            let upd_r = RectF::new(inner.x, y, inner.w, 62.0);
            ui.fill_rect(upd_r, ui.pal.bg_inset);
            ui.stroke_rect(upd_r, ui.pal.border);
            let ux = upd_r.x + 14.0;
            let uy1 = upd_r.y + 6.0;
            let uy2 = upd_r.y + 33.0;

            ui.text(
                RectF::new(ux, uy1, 86.0, 22.0),
                &tr.lbl_software_update,
                9,
                false,
                ui.pal.text_muted,
                TextAlign::Left,
            );
            let chk_w = (upd_r.w - 136.0).max(200.0);
            if ui.checkbox(
                RectF::new(ux + 90.0, uy1, chk_w, 22.0),
                &tr.chk_auto_update,
                &mut cfg.hardware.auto_update_enabled,
            ) {
                action = SettingsAction::ConfigChanged { force_curve: false };
            }
            ui.help_icon(upd_r.right() - 28.0, uy1 + 3.0, &tr.tip_auto_update);

            let (status_str, status_col) = match update_state {
                UpdateState::Idle => (format!("v{}", env!("CARGO_PKG_VERSION")), ui.pal.text_muted),
                UpdateState::Checking => (tr.upd_checking.clone(), ui.pal.text_secondary),
                UpdateState::UpToDate => (tr.upd_up_to_date.clone(), ui.pal.ok),
                UpdateState::Available(info) => (
                    format!("{}: {}", tr.upd_available, info.version),
                    ui.pal.accent,
                ),
                UpdateState::Downloading {
                    version,
                    progress_pct,
                } => (
                    format!("{} {} ({}%)", tr.upd_downloading, version, progress_pct),
                    ui.pal.accent,
                ),
                UpdateState::StagedReady(meta) => (
                    format!("{} {}", meta.version, tr.upd_staged_ready),
                    ui.pal.ok,
                ),
                UpdateState::Error(err) => (format!("{}: {}", tr.upd_failed, err), ui.pal.crit),
            };
            ui.text(
                RectF::new(ux + 90.0, uy2, (upd_r.w - 230.0).max(160.0), 22.0),
                &status_str,
                8,
                matches!(
                    update_state,
                    UpdateState::Available(_) | UpdateState::StagedReady(_)
                ),
                status_col,
                TextAlign::Left,
            );

            let btn_r = RectF::new(upd_r.right() - 116.0, uy2 - 1.0, 104.0, 23.0);
            match update_state {
                UpdateState::Available(info) => {
                    if ui.button(btn_r, &tr.btn_update_now, true, Some(ui.pal.accent)) {
                        action = SettingsAction::DownloadUpdateNow(info.clone());
                    }
                }
                UpdateState::StagedReady(meta) => {
                    if ui.button(btn_r, &tr.btn_restart_update, true, Some(ui.pal.ok)) {
                        action = SettingsAction::ApplyStagedNow(meta.clone());
                    }
                }
                UpdateState::Checking | UpdateState::Downloading { .. } => {
                    let _ = ui.button(btn_r, &tr.btn_check_update, false, None);
                }
                _ => {
                    if ui.button(btn_r, &tr.btn_check_update, false, None) {
                        action = SettingsAction::CheckForUpdate;
                    }
                }
            }

            y += 72.0;

            // Change Log section (wrapped + mouse wheel & draggable scrollbar)
            ui.text(RectF::new(inner.x, y, 220.0, 18.0), &tr.lbl_changelog, 9, false, ui.pal.text_muted, TextAlign::Left);
            y += 22.0;

            let cl_r = RectF::new(inner.x, y, inner.w, (inner.bottom() - y).max(100.0));
            ui.fill_rect(cl_r, ui.pal.bg_inset);
            ui.stroke_rect(cl_r, ui.pal.border);

            let max_cols = ((cl_r.w - 36.0) / 7.2).floor().max(28.0) as usize;
            let mut display_lines: Vec<(bool, String)> = Vec::new();
            for raw in I18n::changelog(cfg.ui.language).lines() {
                let trimmed = raw.trim();
                if trimmed.is_empty() || trimmed.starts_with("# ") {
                    continue;
                }
                if let Some(hdr) = trimmed.strip_prefix("## ") {
                    if !display_lines.is_empty() {
                        display_lines.push((false, String::new()));
                    }
                    display_lines.push((true, hdr.to_string()));
                } else if let Some(item) = trimmed.strip_prefix("- ") {
                    for (idx, chunk) in wrap_text_cols(item, max_cols).into_iter().enumerate() {
                        if idx == 0 {
                            display_lines.push((false, format!("•  {chunk}")));
                        } else {
                            display_lines.push((false, format!("    {chunk}")));
                        }
                    }
                } else {
                    for chunk in wrap_text_cols(trimmed, max_cols) {
                        display_lines.push((false, chunk));
                    }
                }
            }

            let line_h = 19.0;
            let visible = ((cl_r.h - 12.0) / line_h).floor().max(1.0) as usize;
            let max_scroll = display_lines.len().saturating_sub(visible);

            if cl_r.contains(ui.input.mouse_x, ui.input.mouse_y) && ui.input.wheel_delta.abs() > 0.1 {
                if ui.input.wheel_delta > 0.0 {
                    *about_scroll = (*about_scroll).saturating_sub(2);
                } else {
                    *about_scroll = (*about_scroll).saturating_add(2).min(max_scroll);
                }
            }

            // Draggable vertical scrollbar when content overflows
            let sb_track = RectF::new(cl_r.right() - 10.0, cl_r.y + 4.0, 6.0, cl_r.h - 8.0);
            if max_scroll > 0 {
                let thumb_h = ((visible as f32 / display_lines.len() as f32) * sb_track.h)
                    .clamp(22.0, sb_track.h);
                let sb_hit = RectF::new(sb_track.x - 4.0, sb_track.y, 14.0, sb_track.h);
                if ui.input.clicked && sb_hit.contains(ui.input.mouse_x, ui.input.mouse_y) {
                    ui.input.active_id = Some(401);
                }
                if ui.input.active_id == Some(401) && ui.input.mouse_down {
                    let frac = ((ui.input.mouse_y - sb_track.y - thumb_h * 0.5)
                        / (sb_track.h - thumb_h).max(1.0))
                        .clamp(0.0, 1.0);
                    *about_scroll = (frac * max_scroll as f32).round() as usize;
                }
                *about_scroll = (*about_scroll).min(max_scroll);

                let thumb_y = sb_track.y
                    + (*about_scroll as f32 / max_scroll as f32) * (sb_track.h - thumb_h);
                ui.fill_rect(sb_track, ui.pal.bar_track);
                ui.fill_rect(
                    RectF::new(sb_track.x, thumb_y, sb_track.w, thumb_h),
                    if ui.input.active_id == Some(401) || ui.hovered(sb_hit) {
                        ui.pal.accent
                    } else {
                        ui.pal.border_strong
                    },
                );
            } else {
                *about_scroll = 0;
            }

            for (row, (is_hdr, text)) in display_lines
                .iter()
                .skip(*about_scroll)
                .take(visible)
                .enumerate()
            {
                if text.is_empty() {
                    continue;
                }
                let ly = cl_r.y + 6.0 + row as f32 * line_h;
                let left_pad = if *is_hdr { 10.0 } else { 14.0 };
                ui.text(
                    RectF::new(cl_r.x + left_pad, ly, cl_r.w - left_pad - 18.0, line_h),
                    text,
                    if *is_hdr { 9 } else { 8 },
                    *is_hdr,
                    if *is_hdr {
                        ui.pal.accent
                    } else {
                        ui.pal.text_secondary
                    },
                    TextAlign::Left,
                );
            }
        }
    }

    action
}

fn wrap_text_cols(text: &str, max_cols: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0usize;

    for ch in text.chars() {
        let w = if ch.is_ascii() { 1 } else { 2 };
        if cur_w + w > max_cols && !cur.is_empty() {
            // Try breaking cleanly at last ASCII space for English sentences
            if let Some(pos) = cur.rfind(' ') {
                if pos > cur.len() / 2 {
                    let rest = cur[pos + 1..].to_string();
                    cur.truncate(pos);
                    out.push(cur);
                    cur = rest;
                    cur_w = cur.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
                } else {
                    out.push(cur);
                    cur = String::new();
                    cur_w = 0;
                }
            } else {
                out.push(cur);
                cur = String::new();
                cur_w = 0;
            }
        }
        cur.push(ch);
        cur_w += w;
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}
