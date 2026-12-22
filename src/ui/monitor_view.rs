use crate::config::AppConfig;
use crate::core::curve::CurvePoint;
use crate::core::mode::{ControlMode, FirmwarePreset};
use crate::core::scheduler::{DynamicProfile, RegimeNode};
use crate::core::telemetry::{TelemetryRingBuffer, TelemetrySnapshot, TempStats};
use crate::i18n::I18n;
use crate::ui::canvas::{PointF, RectF, TextAlign, UiCtx};
use crate::ui::theme::Color;

pub enum MonitorAction {
    None,
    SelectPreset(FirmwarePreset),
    SetManual { cpu: u8, gpu: u8 },
    ActivateCurve,
    ActivateDynamic(DynamicProfile),
    ApplyCurvePreset(Vec<CurvePoint>),
    SetHistorySeconds(u32),
    ClearHistory,
    JumpToCurveEditor,
    SaveConfig,
}

pub fn render_monitor_view(
    ui: &mut UiCtx<'_>,
    area: RectF,
    snap: &TelemetrySnapshot,
    history: &TelemetryRingBuffer,
    cfg: &mut AppConfig,
    tr: &I18n,
) -> MonitorAction {
    let mut action = MonitorAction::None;
    let gap = if cfg.ui.compact_mode { 8.0 } else { 10.0 };

    // 1. CPU & GPU Telemetry Row
    let card_h = if cfg.ui.compact_mode { 92.0 } else { 102.0 };
    let card_w = (area.w - gap) * 0.5;
    let cpu_rect = RectF::new(area.x, area.y, card_w, card_h);
    let gpu_rect = RectF::new(area.x + card_w + gap, area.y, card_w, card_h);

    let cpu_stats = history.stats(true);
    let gpu_stats = history.stats(false);

    render_channel_card(
        ui,
        cpu_rect,
        "CPU",
        &snap.cpu_model,
        ui.pal.cpu_color,
        ui.pal.accent,
        snap.cpu_rpm,
        snap.cpu_temp,
        cpu_stats,
        snap,
        true,
        cfg,
        tr,
    );
    render_channel_card(
        ui,
        gpu_rect,
        "GPU",
        &snap.gpu_model,
        ui.pal.gpu_color,
        ui.pal.accent,
        snap.gpu_rpm,
        snap.gpu_temp,
        gpu_stats,
        snap,
        false,
        cfg,
        tr,
    );

    // 2. Operating Mode Panel
    let mode_h = match snap.active_mode {
        ControlMode::ManualPwm => 164.0,
        _ => 126.0,
    };
    let mode_y = (area.bottom() - mode_h).max(area.y + card_h + gap + 150.0);
    let mode_rect = RectF::new(area.x, mode_y, area.w, area.bottom() - mode_y);

    // 3. Temperature Oscilloscope Chart
    let chart_y = area.y + card_h + gap;
    let chart_h = (mode_y - chart_y - gap).max(140.0);
    let chart_rect = RectF::new(area.x, chart_y, area.w, chart_h);

    if let Some(a) = render_temp_chart(ui, chart_rect, snap, history, cfg, tr) {
        action = a;
    }

    if let Some(a) = render_mode_panel(ui, mode_rect, snap, cfg, tr) {
        action = a;
    }

    action
}

#[allow(clippy::too_many_arguments)]
fn render_channel_card(
    ui: &mut UiCtx<'_>,
    r: RectF,
    title: &str,
    model: &str,
    bar_start: Color,
    bar_end: Color,
    rpm: Option<u32>,
    temp: Option<u8>,
    stats: TempStats,
    snap: &TelemetrySnapshot,
    is_cpu: bool,
    cfg: &AppConfig,
    tr: &I18n,
) {
    ui.panel(r);
    let inner = r.inset(12.0);

    ui.text(
        RectF::new(inner.x, inner.y, 44.0, 20.0),
        title,
        12,
        true,
        ui.pal.text_primary,
        TextAlign::Left,
    );
    if !model.is_empty() {
        ui.text(
            RectF::new(inner.x + 44.0, inner.y + 2.0, (inner.w - 122.0).max(40.0), 18.0),
            model,
            8,
            false,
            ui.pal.text_muted,
            TextAlign::Left,
        );
    }
    ui.draw_slash_motif(inner.right() - 15.0, inner.y + 4.0, ui.pal.border_strong);

    let tag = match snap.active_mode {
        ControlMode::FirmwarePreset => match snap.active_preset {
            FirmwarePreset::Silent => tr.preset_silent.clone(),
            FirmwarePreset::Balanced => tr.preset_balanced.clone(),
            FirmwarePreset::Turbo => tr.preset_turbo.clone(),
        },
        ControlMode::ManualPwm => {
            let pct = if is_cpu {
                snap.manual_cpu_pct
            } else {
                snap.manual_gpu_pct
            };
            format!("{pct}%")
        }
        ControlMode::FanCurve => {
            let pwm = if is_cpu {
                snap.curve_output_pwm
            } else {
                snap.curve_gpu_output_pwm.or(snap.curve_output_pwm)
            };
            pwm.map(|v| format!("{v}%"))
                .unwrap_or_else(|| "--".into())
        }
        ControlMode::DynamicSchedule => {
            let pwm = if is_cpu {
                snap.dynamic_cpu_pwm
            } else {
                snap.dynamic_gpu_pwm
            };
            pwm.map(|v| format!("{v}%"))
                .unwrap_or_else(|| "--".into())
        }
    };
    ui.text(
        RectF::new(inner.right() - 78.0, inner.y, 58.0, 20.0),
        &tag,
        9,
        false,
        ui.pal.text_muted,
        TextAlign::Right,
    );

    let mid_y = inner.y + 24.0;
    let rpm_text = rpm
        .map(|v| format!("{v} RPM"))
        .unwrap_or_else(|| "-- RPM".into());
    ui.text(
        RectF::new(inner.x, mid_y, inner.w * 0.62, 28.0),
        &rpm_text,
        16,
        true,
        ui.pal.text_primary,
        TextAlign::Left,
    );

    let temp_text = temp
        .map(|t| format!("{t} °C"))
        .unwrap_or_else(|| "-- °C".into());
    ui.text(
        RectF::new(inner.x + inner.w * 0.62, mid_y + 2.0, inner.w * 0.38, 26.0),
        &temp_text,
        14,
        true,
        ui.pal.temp_color(temp),
        TextAlign::Right,
    );

    if cfg.ui.show_rpm_bars {
        let frac = rpm
            .map(|v| (v as f32 / cfg.ui.max_rpm_scale as f32).clamp(0.0, 1.0))
            .unwrap_or(0.0);
        ui.draw_telemetry_bar(
            RectF::new(inner.x, inner.bottom() - 22.0, inner.w, 3.0),
            frac,
            bar_start,
            bar_end,
        );
    }

    let min_s = stats
        .min
        .map(|v| format!("{v:.0}°"))
        .unwrap_or_else(|| "--".into());
    let avg_s = stats
        .avg
        .map(|v| format!("{v:.1}°"))
        .unwrap_or_else(|| "--".into());
    let max_s = stats
        .max
        .map(|v| format!("{v:.0}°"))
        .unwrap_or_else(|| "--".into());
    ui.text(
        RectF::new(inner.x, inner.bottom() - 15.0, inner.w, 15.0),
        &format!(
            "{} {min_s}    {} {avg_s}    {} {max_s}",
            tr.stat_min, tr.stat_avg, tr.stat_max
        ),
        8,
        false,
        ui.pal.text_muted,
        TextAlign::Left,
    );
}

fn render_temp_chart(
    ui: &mut UiCtx<'_>,
    r: RectF,
    snap: &TelemetrySnapshot,
    history: &TelemetryRingBuffer,
    cfg: &AppConfig,
    tr: &I18n,
) -> Option<MonitorAction> {
    let mut action = None;
    ui.panel(r);
    let inner = r.inset(12.0);

    ui.draw_section_heading(inner.x, inner.y + 1.0, &tr.sec_temp_trend);

    let mut rx = inner.right();
    let clear_r = RectF::new(rx - 48.0, inner.y, 48.0, 22.0);
    if ui.button(clear_r, &tr.btn_clear, false, None) {
        action = Some(MonitorAction::ClearHistory);
    }
    rx -= 54.0;
    for &secs in &[300u32, 120u32, 60u32] {
        let br = RectF::new(rx - 44.0, inner.y, 44.0, 22.0);
        if ui.button(br, &format!("{secs}s"), cfg.acquisition.history_seconds == secs, None) {
            action = Some(MonitorAction::SetHistorySeconds(secs));
        }
        rx -= 48.0;
    }

    let plot_outer = RectF::new(inner.x, inner.y + 30.0, inner.w, (inner.h - 30.0).max(80.0));
    let pad_l = 34.0;
    let pad_r = 60.0;
    let pad_t = 6.0;
    let pad_b = 20.0;
    let plot = RectF::new(
        plot_outer.x + pad_l,
        plot_outer.y + pad_t,
        (plot_outer.w - pad_l - pad_r).max(40.0),
        (plot_outer.h - pad_t - pad_b).max(40.0),
    );

    ui.fill_rect(plot, ui.pal.bg_inset);
    ui.stroke_rect(plot, ui.pal.border);

    let (y_min, y_max) = if cfg.chart.y_axis_auto {
        let mut lo = 100.0_f64;
        let mut hi = 40.0_f64;
        for p in history.iter() {
            if let Some(c) = p.cpu_temp {
                lo = lo.min(c);
                hi = hi.max(c);
            }
            if let Some(g) = p.gpu_temp {
                lo = lo.min(g);
                hi = hi.max(g);
            }
        }
        if lo >= hi {
            (30.0, 100.0)
        } else {
            (((lo - 8.0) / 10.0).floor() * 10.0, ((hi + 8.0) / 10.0).ceil() * 10.0)
        }
    } else {
        (cfg.chart.y_min_temp as f64, cfg.chart.y_max_temp as f64)
    };
    let y_span = (y_max - y_min).max(20.0);
    let win_s = cfg.acquisition.history_seconds as f64;

    let temp_to_y = |t: f64| -> f32 {
        let norm = ((t - y_min) / y_span).clamp(0.0, 1.0) as f32;
        plot.bottom() - norm * plot.h
    };
    let rel_to_x = |rel_s: f64| -> f32 {
        let norm = ((rel_s + win_s) / win_s).clamp(0.0, 1.0) as f32;
        plot.x + norm * plot.w
    };

    let start_t = (y_min / 10.0).ceil() as i32 * 10;
    let end_t = (y_max / 10.0).floor() as i32 * 10;
    let mut t_tick = start_t;
    while t_tick <= end_t {
        let y = temp_to_y(t_tick as f64);
        let major = t_tick % 20 == 0;
        if cfg.chart.show_grid {
            ui.line(
                plot.x + 1.0,
                y,
                plot.right() - 1.0,
                y,
                if major {
                    ui.pal.grid_major
                } else {
                    ui.pal.grid_minor
                },
            );
        }
        if major {
            ui.text(
                RectF::new(plot_outer.x, y - 8.0, pad_l - 4.0, 16.0),
                &format!("{t_tick}°"),
                8,
                false,
                ui.pal.text_muted,
                TextAlign::Right,
            );
        }
        t_tick += 10;
    }

    let x_step = if win_s <= 65.0 {
        15.0
    } else if win_s <= 150.0 {
        30.0
    } else {
        60.0
    };
    let mut rel = 0.0;
    while rel >= -win_s - 0.1 {
        let x = rel_to_x(rel);
        if cfg.chart.show_grid && rel < -0.5 && rel > -win_s + 0.5 {
            ui.line(x, plot.y + 1.0, x, plot.bottom() - 1.0, ui.pal.grid_major);
        }
        let lbl = if rel.abs() < 0.5 {
            "0s".to_string()
        } else {
            format!("{:.0}s", rel)
        };
        ui.text(
            RectF::new(x - 20.0, plot.bottom() + 2.0, 40.0, 16.0),
            &lbl,
            8,
            false,
            ui.pal.text_muted,
            TextAlign::Center,
        );
        rel -= x_step;
    }

    let now_t = snap.timestamp_sec;
    let mut cpu_pts: Vec<PointF> = Vec::with_capacity(history.len());
    let mut gpu_pts: Vec<PointF> = Vec::with_capacity(history.len());

    for p in history.iter() {
        let rx_s = p.t_sec - now_t;
        if rx_s < -win_s - 1.0 {
            continue;
        }
        let x = ui.sf(rel_to_x(rx_s));
        if let Some(c) = p.cpu_temp {
            cpu_pts.push(PointF {
                x,
                y: ui.sf(temp_to_y(c)),
            });
        }
        if let Some(g) = p.gpu_temp {
            gpu_pts.push(PointF {
                x,
                y: ui.sf(temp_to_y(g)),
            });
        }
    }

    let lw = ui.sf(cfg.chart.line_width);
    let base_y = ui.sf(plot.bottom() - 1.0);
    let show_fill = cfg.chart.show_area_fill;
    let cpu_col = ui.pal.cpu_color;
    let gpu_col = ui.pal.gpu_color;

    ui.gdiplus.with_graphics(ui.hdc, |gp, g| {
        if show_fill && gpu_pts.len() >= 2 {
            let mut poly = gpu_pts.clone();
            poly.push(PointF {
                x: gpu_pts.last().unwrap().x,
                y: base_y,
            });
            poly.push(PointF {
                x: gpu_pts.first().unwrap().x,
                y: base_y,
            });
            gp.fill_polygon_aa(g, &poly, Color::rgba(gpu_col.r, gpu_col.g, gpu_col.b, 26));
        }
        if show_fill && cpu_pts.len() >= 2 {
            let mut poly = cpu_pts.clone();
            poly.push(PointF {
                x: cpu_pts.last().unwrap().x,
                y: base_y,
            });
            poly.push(PointF {
                x: cpu_pts.first().unwrap().x,
                y: base_y,
            });
            gp.fill_polygon_aa(g, &poly, Color::rgba(cpu_col.r, cpu_col.g, cpu_col.b, 30));
        }
        gp.draw_lines_aa(g, &gpu_pts, gpu_col, lw);
        gp.draw_lines_aa(g, &cpu_pts, cpu_col, lw);

        if let Some(last_g) = gpu_pts.last() {
            gp.fill_circle_aa(g, last_g.x, last_g.y, ui.sf(2.8), gpu_col);
        }
        if let Some(last_c) = cpu_pts.last() {
            gp.fill_circle_aa(g, last_c.x, last_c.y, ui.sf(2.8), cpu_col);
        }
    });

    // Live CPU & GPU temperature labels tracking the 0s rightmost plotted points (with anti-overlap)
    let mut cpu_ly = snap.cpu_temp.map(|t| temp_to_y(t as f64));
    let mut gpu_ly = snap.gpu_temp.map(|t| temp_to_y(t as f64));
    if let (Some(cy), Some(gy)) = (cpu_ly, gpu_ly) {
        let min_gap = 15.0_f32;
        let diff = cy - gy;
        if diff.abs() < min_gap {
            let push = (min_gap - diff.abs()) * 0.5;
            if diff <= 0.0 {
                cpu_ly = Some((cy - push).max(plot.y + 7.0));
                gpu_ly = Some((gy + push).min(plot.bottom() - 7.0));
            } else {
                cpu_ly = Some((cy + push).min(plot.bottom() - 7.0));
                gpu_ly = Some((gy - push).max(plot.y + 7.0));
            }
        }
    }

    let lbl_x = plot.right() + 5.0;
    let lbl_w = (pad_r - 6.0).max(46.0);
    if let (Some(ct), Some(cy)) = (snap.cpu_temp, cpu_ly) {
        ui.text(
            RectF::new(lbl_x, cy - 7.0, lbl_w, 14.0),
            &format!("CPU {ct}°"),
            8,
            true,
            cpu_col,
            TextAlign::Left,
        );
    }
    if let (Some(gt), Some(gy)) = (snap.gpu_temp, gpu_ly) {
        ui.text(
            RectF::new(lbl_x, gy - 7.0, lbl_w, 14.0),
            &format!("GPU {gt}°"),
            8,
            true,
            gpu_col,
            TextAlign::Left,
        );
    }

    if cfg.chart.show_crosshair && plot.contains(ui.input.mouse_x, ui.input.mouse_y) {
        let mx = ui.input.mouse_x;
        let my = ui.input.mouse_y;
        ui.line(mx, plot.y + 1.0, mx, plot.bottom() - 1.0, ui.pal.border_strong);
        ui.line(plot.x + 1.0, my, plot.right() - 1.0, my, ui.pal.border_strong);

        let hover_rel = ((mx - plot.x) / plot.w) as f64 * win_s - win_s;
        let hover_temp = y_min + ((plot.bottom() - my) / plot.h) as f64 * y_span;

        let tip_w = 112.0;
        let tip_h = 22.0;
        let tx = if mx + tip_w + 10.0 > plot.right() {
            mx - tip_w - 8.0
        } else {
            mx + 8.0
        };
        let ty = (my - tip_h - 6.0).max(plot.y + 4.0);
        let tip_r = RectF::new(tx, ty, tip_w, tip_h);
        ui.fill_rect(tip_r, ui.pal.bg_panel);
        ui.stroke_rect(tip_r, ui.pal.border_strong);
        ui.text(
            tip_r,
            &format!("{hover_temp:.1} °C  ({hover_rel:.0}s)"),
            8,
            false,
            ui.pal.text_primary,
            TextAlign::Center,
        );
    }

    action
}

fn render_mode_panel(
    ui: &mut UiCtx<'_>,
    r: RectF,
    snap: &TelemetrySnapshot,
    cfg: &mut AppConfig,
    tr: &I18n,
) -> Option<MonitorAction> {
    let mut action = None;
    ui.panel(r);
    let inner = r.inset(12.0);

    ui.draw_section_heading(inner.x, inner.y + 5.0, &tr.sec_op_mode);

    let tab_w = 74.0;
    let tab_h = 28.0;
    let modes = [
        (ControlMode::FirmwarePreset, tr.mode_firmware.as_str()),
        (ControlMode::ManualPwm, tr.mode_manual.as_str()),
        (ControlMode::FanCurve, tr.mode_curve.as_str()),
        (ControlMode::DynamicSchedule, tr.mode_dynamic.as_str()),
    ];
    let start_x = inner.right() - tab_w * 4.0 - 6.0;
    for (i, (mode, label)) in modes.iter().enumerate() {
        let tr_rect = RectF::new(start_x + (tab_w + 2.0) * i as f32, inner.y, tab_w, tab_h);
        let active = snap.active_mode == *mode;
        if ui.underline_tab(tr_rect, label, active) && !active {
            action = Some(match mode {
                ControlMode::FirmwarePreset => MonitorAction::SelectPreset(snap.active_preset),
                ControlMode::ManualPwm => MonitorAction::SetManual {
                    cpu: cfg.hardware.manual_cpu_pct,
                    gpu: cfg.hardware.manual_gpu_pct,
                },
                ControlMode::FanCurve => MonitorAction::ActivateCurve,
                ControlMode::DynamicSchedule => {
                    MonitorAction::ActivateDynamic(cfg.hardware.dynamic_profile)
                }
            });
        }
    }

    let sep_y = inner.y + 36.0;
    ui.line(inner.x, sep_y, inner.right(), sep_y, ui.pal.border);
    let body_y = sep_y + 12.0;

    match snap.active_mode {
        ControlMode::FirmwarePreset => {
            let gap = 10.0;
            let tw = (inner.w - gap * 2.0) / 3.0;
            let presets = [
                (FirmwarePreset::Silent, tr.preset_silent.as_str()),
                (FirmwarePreset::Balanced, tr.preset_balanced.as_str()),
                (FirmwarePreset::Turbo, tr.preset_turbo.as_str()),
            ];
            for (i, (preset, label)) in presets.iter().enumerate() {
                let tr_rect = RectF::new(inner.x + (tw + gap) * i as f32, body_y, tw, 46.0);
                let selected = snap.active_preset == *preset;
                let hov = ui.hovered(tr_rect);
                let bg = if selected {
                    ui.pal.accent.blend_over(
                        ui.pal.bg_panel,
                        if ui.pal.is_dark { 0.14 } else { 0.08 },
                    )
                } else if hov {
                    ui.pal.bg_widget_hover
                } else {
                    ui.pal.bg_inset
                };
                ui.fill_rect(tr_rect, bg);
                ui.stroke_rect(
                    tr_rect,
                    if selected {
                        ui.pal.border_strong
                    } else {
                        ui.pal.border
                    },
                );
                if selected {
                    ui.fill_rect(
                        RectF::new(tr_rect.x, tr_rect.bottom() - 2.0, tr_rect.w, 2.0),
                        ui.pal.accent,
                    );
                }
                ui.text(
                    tr_rect,
                    label,
                    10,
                    selected,
                    if selected {
                        ui.pal.text_primary
                    } else {
                        ui.pal.text_secondary
                    },
                    TextAlign::Center,
                );
                if ui.clicked(tr_rect) {
                    cfg.hardware.default_preset = *preset;
                    action = Some(MonitorAction::SelectPreset(*preset));
                }
            }
        }
        ControlMode::ManualPwm => {
            let mut changed = false;
            let label_w = 68.0;
            let val_w = 42.0;
            let sync_w = 62.0;
            let slider_w = (inner.w - label_w - val_w - sync_w - 20.0).max(120.0);

            let y1 = body_y;
            ui.text(
                RectF::new(inner.x, y1, label_w, 24.0),
                &tr.lbl_cpu_fan,
                9,
                false,
                ui.pal.text_secondary,
                TextAlign::Left,
            );
            let mut cpu_v = cfg.hardware.manual_cpu_pct as f64;
            if ui.slider_f64(
                101,
                RectF::new(inner.x + label_w, y1, slider_w, 24.0),
                &mut cpu_v,
                0.0,
                100.0,
                1.0,
            ) {
                cfg.hardware.manual_cpu_pct = cpu_v.round() as u8;
                if cfg.hardware.link_manual_sliders {
                    cfg.hardware.manual_gpu_pct = cfg.hardware.manual_cpu_pct;
                }
                changed = true;
            }
            ui.text(
                RectF::new(inner.x + label_w + slider_w + 6.0, y1, val_w, 24.0),
                &format!("{}%", cfg.hardware.manual_cpu_pct),
                9,
                true,
                ui.pal.text_primary,
                TextAlign::Right,
            );
            if ui.checkbox(
                RectF::new(inner.right() - sync_w, y1, sync_w, 24.0),
                &tr.chk_sync,
                &mut cfg.hardware.link_manual_sliders,
            ) {
                if cfg.hardware.link_manual_sliders {
                    cfg.hardware.manual_gpu_pct = cfg.hardware.manual_cpu_pct;
                    changed = true;
                } else {
                    action = Some(MonitorAction::SaveConfig);
                }
            }

            let y2 = body_y + 30.0;
            ui.text(
                RectF::new(inner.x, y2, label_w, 24.0),
                &tr.lbl_gpu_fan,
                9,
                false,
                ui.pal.text_secondary,
                TextAlign::Left,
            );
            let mut gpu_v = cfg.hardware.manual_gpu_pct as f64;
            if ui.slider_f64(
                102,
                RectF::new(inner.x + label_w, y2, slider_w, 24.0),
                &mut gpu_v,
                0.0,
                100.0,
                1.0,
            ) {
                cfg.hardware.manual_gpu_pct = gpu_v.round() as u8;
                if cfg.hardware.link_manual_sliders {
                    cfg.hardware.manual_cpu_pct = cfg.hardware.manual_gpu_pct;
                }
                changed = true;
            }
            ui.text(
                RectF::new(inner.x + label_w + slider_w + 6.0, y2, val_w, 24.0),
                &format!("{}%", cfg.hardware.manual_gpu_pct),
                9,
                true,
                ui.pal.text_primary,
                TextAlign::Right,
            );

            if changed {
                action = Some(MonitorAction::SetManual {
                    cpu: cfg.hardware.manual_cpu_pct,
                    gpu: cfg.hardware.manual_gpu_pct,
                });
            }

            let y3 = body_y + 64.0;
            ui.text(
                RectF::new(inner.x, y3, label_w, 24.0),
                &tr.lbl_quick_presets,
                9,
                false,
                ui.pal.text_muted,
                TextAlign::Left,
            );
            let mut bx = inner.x + label_w;
            for &pct in &[30u8, 50, 65, 80, 90, 100] {
                let is_cur =
                    cfg.hardware.manual_cpu_pct == pct && cfg.hardware.manual_gpu_pct == pct;
                let br = RectF::new(bx, y3, 52.0, 24.0);
                if ui.button(br, &format!("{pct}%"), is_cur, None) {
                    cfg.hardware.manual_cpu_pct = pct;
                    cfg.hardware.manual_gpu_pct = pct;
                    action = Some(MonitorAction::SetManual { cpu: pct, gpu: pct });
                }
                bx += 58.0;
            }
        }
        ControlMode::FanCurve => {
            if cfg.curve.separate_cpu_gpu {
                let ct = snap
                    .curve_smooth_temp
                    .map(|t| format!("{t:.0}°C"))
                    .unwrap_or_else(|| "--°C".into());
                let cp = snap
                    .curve_output_pwm
                    .map(|p| format!("{p}%"))
                    .unwrap_or_else(|| "--%".into());
                let gt = snap
                    .curve_gpu_smooth_temp
                    .map(|t| format!("{t:.0}°C"))
                    .unwrap_or_else(|| "--°C".into());
                let gp = snap
                    .curve_gpu_output_pwm
                    .map(|p| format!("{p}%"))
                    .unwrap_or_else(|| "--%".into());

                ui.text(
                    RectF::new(inner.x, body_y, 145.0, 24.0),
                    &format!("CPU {ct} → {cp}"),
                    10,
                    true,
                    ui.pal.cpu_color,
                    TextAlign::Left,
                );
                ui.text(
                    RectF::new(inner.x + 156.0, body_y, 145.0, 24.0),
                    &format!("GPU {gt} → {gp}"),
                    10,
                    true,
                    ui.pal.gpu_color,
                    TextAlign::Left,
                );
            } else {
                let smooth_s = snap
                    .curve_smooth_temp
                    .map(|t| format!("{t:.1} °C"))
                    .unwrap_or_else(|| "-- °C".into());
                let pwm_s = snap
                    .curve_output_pwm
                    .map(|p| format!("{p}%"))
                    .unwrap_or_else(|| "--%".into());

                ui.text(
                    RectF::new(inner.x, body_y, 68.0, 24.0),
                    &tr.lbl_ref_temp,
                    9,
                    false,
                    ui.pal.text_muted,
                    TextAlign::Left,
                );
                ui.text(
                    RectF::new(inner.x + 70.0, body_y, 70.0, 24.0),
                    &smooth_s,
                    10,
                    true,
                    ui.pal.text_primary,
                    TextAlign::Left,
                );
                ui.text(
                    RectF::new(inner.x + 150.0, body_y, 72.0, 24.0),
                    &tr.lbl_target_pwm,
                    9,
                    false,
                    ui.pal.text_muted,
                    TextAlign::Left,
                );
                ui.text(
                    RectF::new(inner.x + 224.0, body_y, 60.0, 24.0),
                    &pwm_s,
                    10,
                    true,
                    ui.pal.accent,
                    TextAlign::Left,
                );
            }

            let edit_r = RectF::new(inner.right() - 84.0, body_y, 84.0, 24.0);
            if ui.button(edit_r, &tr.btn_edit_curve, true, Some(ui.pal.accent)) {
                action = Some(MonitorAction::JumpToCurveEditor);
            }

            let y2 = body_y + 34.0;
            ui.text(
                RectF::new(inner.x, y2, 68.0, 24.0),
                &tr.lbl_curve_schemes,
                9,
                false,
                ui.pal.text_muted,
                TextAlign::Left,
            );
            let quiet_pts = CurvePoint::preset_quiet();
            let bal_pts = CurvePoint::preset_balanced();
            let agg_pts = CurvePoint::preset_aggressive();
            let check_eq = |target: &Vec<CurvePoint>| {
                if cfg.curve.separate_cpu_gpu {
                    cfg.curve.cpu_points == *target && cfg.curve.gpu_points == *target
                } else {
                    cfg.curve.points == *target
                }
            };
            let is_q = check_eq(&quiet_pts);
            let is_b = check_eq(&bal_pts);
            let is_a = check_eq(&agg_pts);

            if ui.button(RectF::new(inner.x + 70.0, y2, 72.0, 24.0), &tr.scheme_quiet, is_q, None) {
                action = Some(MonitorAction::ApplyCurvePreset(quiet_pts));
            }
            if ui.button(RectF::new(inner.x + 148.0, y2, 72.0, 24.0), &tr.scheme_balanced, is_b, None) {
                action = Some(MonitorAction::ApplyCurvePreset(bal_pts));
            }
            if ui.button(RectF::new(inner.x + 226.0, y2, 78.0, 24.0), &tr.scheme_aggressive, is_a, None) {
                action = Some(MonitorAction::ApplyCurvePreset(agg_pts));
            }
        }
        ControlMode::DynamicSchedule => {
            // Row 1: Active regime node badge + thermal-wall indicator + live dual PWM
            let (node_label, node_color) = match snap.dynamic_node {
                RegimeNode::IdleSilent => (tr.node_idle.as_str(), ui.pal.ok),
                RegimeNode::BurstAbsorb => (tr.node_burst.as_str(), ui.pal.cpu_color),
                RegimeNode::CpuSustained => (tr.node_cpu_sust.as_str(), ui.pal.warn),
                RegimeNode::GpuDominant => (tr.node_gpu_dom.as_str(), ui.pal.gpu_color),
                RegimeNode::DualHeatpipe => (tr.node_dual.as_str(), ui.pal.accent),
                RegimeNode::CooldownDecay => (tr.node_cooldown.as_str(), ui.pal.text_secondary),
                RegimeNode::EmergencyClamp => (tr.node_emergency.as_str(), ui.pal.crit),
            };

            ui.text(
                RectF::new(inner.x, body_y, 68.0, 24.0),
                &tr.lbl_dyn_node,
                9,
                false,
                ui.pal.text_muted,
                TextAlign::Left,
            );
            let pill_r = RectF::new(inner.x + 70.0, body_y + 1.0, 96.0, 22.0);
            let pill_bg = node_color.blend_over(
                ui.pal.bg_panel,
                if ui.pal.is_dark { 0.16 } else { 0.10 },
            );
            ui.fill_rect(pill_r, pill_bg);
            ui.stroke_rect(pill_r, node_color);
            ui.text(pill_r, node_label, 9, true, node_color, TextAlign::Center);

            if snap.dynamic_saturated {
                let sat_r = RectF::new(pill_r.right() + 8.0, body_y + 1.0, 76.0, 22.0);
                let sat_bg = ui.pal.warn.blend_over(
                    ui.pal.bg_panel,
                    if ui.pal.is_dark { 0.16 } else { 0.10 },
                );
                ui.fill_rect(sat_r, sat_bg);
                ui.stroke_rect(sat_r, ui.pal.warn);
                ui.text(
                    sat_r,
                    &tr.lbl_dyn_saturated,
                    8,
                    false,
                    ui.pal.warn,
                    TextAlign::Center,
                );
            }

            let cp = snap
                .dynamic_cpu_pwm
                .map(|v| format!("{v}%"))
                .unwrap_or_else(|| "--%".into());
            let gp = snap
                .dynamic_gpu_pwm
                .map(|v| format!("{v}%"))
                .unwrap_or_else(|| "--%".into());
            ui.text(
                RectF::new(inner.right() - 190.0, body_y, 190.0, 24.0),
                &format!("CPU {cp}   ·   GPU {gp}"),
                10,
                true,
                ui.pal.text_primary,
                TextAlign::Right,
            );

            // Row 2: Dynamic aggressiveness profile selector + live CPU load / GPU power
            let y2 = body_y + 34.0;
            ui.text(
                RectF::new(inner.x, y2, 68.0, 24.0),
                &tr.lbl_dyn_profile,
                9,
                false,
                ui.pal.text_muted,
                TextAlign::Left,
            );
            let profiles = [
                (DynamicProfile::Quiet, tr.scheme_quiet.as_str()),
                (DynamicProfile::Balanced, tr.scheme_balanced.as_str()),
                (DynamicProfile::Performance, tr.preset_balanced.as_str()),
            ];
            for (i, (prof, lbl)) in profiles.iter().enumerate() {
                let br = RectF::new(inner.x + 70.0 + i as f32 * 78.0, y2, 72.0, 24.0);
                let active = snap.dynamic_profile == *prof;
                if ui.button(br, lbl, active, if active { Some(ui.pal.accent) } else { None })
                    && !active
                {
                    cfg.hardware.dynamic_profile = *prof;
                    action = Some(MonitorAction::ActivateDynamic(*prof));
                }
            }

            let pwr_s = snap
                .dynamic_gpu_power_w
                .map(|w| format!("{w:.0}W"))
                .unwrap_or_else(|| "--W".into());
            ui.text(
                RectF::new(inner.right() - 180.0, y2, 180.0, 24.0),
                &format!("CPU {:.0}%  ·  GPU {pwr_s}", snap.dynamic_cpu_load_pct),
                9,
                false,
                ui.pal.text_muted,
                TextAlign::Right,
            );
        }
    }

    action
}
