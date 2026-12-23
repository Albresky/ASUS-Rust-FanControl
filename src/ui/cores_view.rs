use crate::config::AppConfig;
use crate::core::telemetry::{TelemetryRingBuffer, TelemetrySnapshot};
use crate::i18n::I18n;
use crate::ui::canvas::{PointF, RectF, TextAlign, UiCtx};
use crate::ui::theme::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoresDetailMode {
    Heatmap,
    Bars,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeatmapColorMode {
    Absolute,
    Delta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarsSortMode {
    ByIndex,
    ByTempDesc,
}

#[derive(Debug, Clone, Copy)]
pub struct CoresViewState {
    pub detail_mode: CoresDetailMode,
    pub heatmap_mode: HeatmapColorMode,
    pub sort_mode: BarsSortMode,
    pub locked_core: Option<usize>,
}

impl Default for CoresViewState {
    fn default() -> Self {
        Self {
            detail_mode: CoresDetailMode::Heatmap,
            heatmap_mode: HeatmapColorMode::Absolute,
            sort_mode: BarsSortMode::ByIndex,
            locked_core: None,
        }
    }
}

pub enum CoresAction {
    None,
    SetHistorySeconds(u32),
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    let t = t.clamp(0.0, 1.0);
    (a as f32 + (b as f32 - a as f32) * t).round() as u8
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    Color::rgb(lerp_u8(a.r, b.r, t), lerp_u8(a.g, b.g, t), lerp_u8(a.b, b.b, t))
}

/// Absolute temperature heatmap palette (cool slate-blue -> teal -> amber -> crimson)
fn abs_temp_color(temp: f64, is_dark: bool) -> Color {
    let stops = if is_dark {
        [
            (38.0, Color::rgb(30, 58, 95)),
            (55.0, Color::rgb(26, 118, 134)),
            (72.0, Color::rgb(217, 136, 36)),
            (88.0, Color::rgb(212, 52, 62)),
        ]
    } else {
        [
            (38.0, Color::rgb(174, 212, 245)),
            (55.0, Color::rgb(96, 182, 178)),
            (72.0, Color::rgb(235, 162, 54)),
            (88.0, Color::rgb(214, 54, 68)),
        ]
    };
    if temp <= stops[0].0 {
        return stops[0].1;
    }
    for i in 1..stops.len() {
        if temp <= stops[i].0 {
            let t = ((temp - stops[i - 1].0) / (stops[i].0 - stops[i - 1].0)) as f32;
            return lerp_color(stops[i - 1].1, stops[i].1, t);
        }
    }
    stops[stops.len() - 1].1
}

/// Relative Delta-from-Median palette (-8C cool blue -> 0C neutral -> +5C amber -> +10C crimson)
fn delta_temp_color(delta: f64, is_dark: bool) -> Color {
    let cool = if is_dark {
        Color::rgb(42, 108, 184)
    } else {
        Color::rgb(104, 168, 232)
    };
    let neutral = if is_dark {
        Color::rgb(44, 47, 54)
    } else {
        Color::rgb(228, 231, 237)
    };
    let warm = Color::rgb(228, 152, 38);
    let hot = Color::rgb(216, 48, 64);

    if delta < 0.0 {
        let t = ((-delta) / 8.0).clamp(0.0, 1.0) as f32;
        lerp_color(neutral, cool, t)
    } else if delta <= 5.0 {
        let t = (delta / 5.0).clamp(0.0, 1.0) as f32;
        lerp_color(neutral, warm, t)
    } else {
        let t = ((delta - 5.0) / 6.0).clamp(0.0, 1.0) as f32;
        lerp_color(warm, hot, t)
    }
}

pub fn render_cores_view(
    ui: &mut UiCtx<'_>,
    area: RectF,
    snap: &TelemetrySnapshot,
    history: &TelemetryRingBuffer,
    cfg: &AppConfig,
    state: &mut CoresViewState,
    tr: &I18n,
) -> CoresAction {
    let mut action = CoresAction::None;
    let gap = 10.0;
    let core_count = snap.core_temps.len();
    if let Some(lc) = state.locked_core {
        if lc >= core_count {
            state.locked_core = None;
        }
    }

    // Compute live per-core summary
    let (live_min, live_med, live_max, live_hot_idx) = if core_count > 0 {
        let mut sorted = snap.core_temps.clone();
        sorted.sort_unstable();
        let mid = sorted.len() / 2;
        let med = if sorted.len() % 2 == 1 {
            sorted[mid] as f64
        } else {
            (sorted[mid - 1] as f64 + sorted[mid] as f64) * 0.5
        };
        let mut hi = 0u8;
        let mut hi_i = 0usize;
        let mut lo = u8::MAX;
        for (i, &t) in snap.core_temps.iter().enumerate() {
            if t < lo {
                lo = t;
            }
            if t > hi {
                hi = t;
                hi_i = i;
            }
        }
        (Some(lo as f64), Some(med), Some(hi as f64), Some(hi_i))
    } else {
        (None, None, None, None)
    };
    let live_spread = match (live_max, live_min) {
        (Some(hi), Some(lo)) => Some(hi - lo),
        _ => None,
    };

    // 1. Top Summary & Diagnostic Bar (40px)
    let top_h = 40.0;
    let top_r = RectF::new(area.x, area.y, area.w, top_h);
    ui.panel(top_r);
    {
        let inner = RectF::new(top_r.x + 12.0, top_r.y + 8.0, top_r.w - 24.0, 24.0);
        ui.draw_section_heading(inner.x, inner.y + 3.0, &tr.sec_cores_overview);

        // Live ΔT diagnostic pill
        let dt_text = match (live_spread, live_hot_idx) {
            (Some(dt), Some(hi)) => format!("{} {:.0}°C (C{})", tr.lbl_core_spread, dt, hi),
            _ => format!("{} --", tr.lbl_core_spread),
        };
        let dt_warn = live_spread.is_some_and(|d| d >= 10.0);
        let dt_color = if dt_warn {
            ui.pal.warn
        } else {
            ui.pal.cpu_color
        };
        let pill_r = RectF::new(inner.x + 122.0, inner.y + 1.0, 146.0, 22.0);
        ui.fill_rect(
            pill_r,
            dt_color.blend_over(ui.pal.bg_panel, if ui.pal.is_dark { 0.16 } else { 0.09 }),
        );
        ui.stroke_rect(pill_r, dt_color);
        ui.text(pill_r, &dt_text, 8, true, dt_color, TextAlign::Center);

        // Median readout
        if let Some(med) = live_med {
            ui.text(
                RectF::new(pill_r.right() + 10.0, inner.y + 1.0, 96.0, 22.0),
                &format!("{} {:.0}°C", tr.lbl_core_median, med),
                9,
                false,
                ui.pal.text_secondary,
                TextAlign::Left,
            );
        }

        // Source tag + `?` tooltip
        let src_x = pill_r.right() + 108.0;
        if snap.core_temp_estimated {
            ui.text(
                RectF::new(src_x, inner.y + 1.0, 74.0, 22.0),
                &tr.lbl_core_est,
                8,
                false,
                ui.pal.text_muted,
                TextAlign::Left,
            );
            ui.help_icon(src_x + 74.0, inner.y + 4.0, &tr.tip_core_est);
        }

        // Right time-window buttons
        let mut rx = inner.right();
        for &secs in &[300u32, 120u32, 60u32] {
            let br = RectF::new(rx - 42.0, inner.y + 1.0, 42.0, 22.0);
            if ui.button(br, &format!("{secs}s"), cfg.acquisition.history_seconds == secs, None) {
                action = CoresAction::SetHistorySeconds(secs);
            }
            rx -= 46.0;
        }
    }

    // Split remaining height: Upper Envelope Chart (~46%) + Lower Detail Panel (~54%)
    let rem_y = top_r.bottom() + gap;
    let rem_h = (area.bottom() - rem_y).max(260.0);
    let env_h = ((rem_h - gap) * 0.46).max(130.0);
    let env_r = RectF::new(area.x, rem_y, area.w, env_h);
    let det_r = RectF::new(area.x, env_r.bottom() + gap, area.w, (rem_h - env_h - gap).max(130.0));

    // Shared plot horizontal geometry so Upper Envelope and Lower Heatmap align pixel-for-pixel!
    let pad_l = 36.0;
    let pad_r = 68.0;
    let plot_x = area.x + 12.0 + pad_l;
    let plot_w = (area.w - 24.0 - pad_l - pad_r).max(80.0);

    let win_s = cfg.acquisition.history_seconds as f64;
    let latest_t = snap.timestamp_sec;

    // Detect synchronized hover time across BOTH upper envelope plot and lower heatmap plot
    let env_plot = RectF::new(plot_x, env_r.y + 38.0, plot_w, (env_r.h - 62.0).max(60.0));
    let hm_plot = RectF::new(plot_x, det_r.y + 42.0, plot_w, (det_r.h - 60.0).max(60.0));

    let hovered_rel_s: Option<f64> = if ui.hovered(env_plot)
        || (state.detail_mode == CoresDetailMode::Heatmap && ui.hovered(hm_plot))
    {
        let frac = ((ui.input.mouse_x - plot_x) / plot_w).clamp(0.0, 1.0) as f64;
        Some(frac * win_s - win_s)
    } else {
        None
    };

    // 2. Render Upper Panel: Envelope Band + Median + Hotspot + Locked Core
    render_envelope_panel(
        ui,
        env_r,
        env_plot,
        history,
        cfg,
        state,
        latest_t,
        win_s,
        hovered_rel_s,
        tr,
    );

    // 3. Render Lower Panel: Heatmap (Abs / ΔT) or Bars (By Core / By Temp)
    render_detail_panel(
        ui,
        det_r,
        hm_plot,
        snap,
        history,
        state,
        latest_t,
        win_s,
        hovered_rel_s,
        tr,
    );

    action
}

#[allow(clippy::too_many_arguments)]
fn render_envelope_panel(
    ui: &mut UiCtx<'_>,
    r: RectF,
    plot: RectF,
    history: &TelemetryRingBuffer,
    cfg: &AppConfig,
    state: &mut CoresViewState,
    latest_t: f64,
    win_s: f64,
    hovered_rel_s: Option<f64>,
    tr: &I18n,
) {
    ui.panel(r);
    let inner = r.inset(12.0);
    ui.draw_section_heading(inner.x, inner.y + 1.0, &tr.sec_cores_envelope);

    // Legend + locked core clear button
    let mut lx = inner.right();
    if let Some(lc) = state.locked_core {
        let clr = RectF::new(lx - 96.0, inner.y, 96.0, 20.0);
        if ui.button(clr, &format!("C{lc}  ×"), true, Some(ui.pal.accent)) {
            state.locked_core = None;
        }
        lx -= 104.0;
    }
    ui.text(
        RectF::new(lx - 210.0, inner.y + 1.0, 210.0, 18.0),
        &tr.lbl_envelope_legend,
        8,
        false,
        ui.pal.text_muted,
        TextAlign::Right,
    );

    ui.fill_rect(plot, ui.pal.bg_inset);
    ui.stroke_rect(plot, ui.pal.border);

    let y_min = cfg.chart.y_min_temp as f64;
    let y_max = cfg.chart.y_max_temp as f64;
    let y_span = (y_max - y_min).max(20.0);

    let temp_to_y = |t: f64| -> f32 {
        let norm = ((t - y_min) / y_span).clamp(0.0, 1.0) as f32;
        plot.bottom() - norm * plot.h
    };
    let rel_to_x = |rel_s: f64| -> f32 {
        let norm = ((rel_s + win_s) / win_s).clamp(0.0, 1.0) as f32;
        plot.x + norm * plot.w
    };

    // Gridlines
    let start_t = (y_min / 20.0).ceil() as i32 * 20;
    let end_t = (y_max / 20.0).floor() as i32 * 20;
    let mut t_tick = start_t;
    while t_tick <= end_t {
        let y = temp_to_y(t_tick as f64);
        ui.line(plot.x + 1.0, y, plot.right() - 1.0, y, ui.pal.grid_major);
        ui.text(
            RectF::new(inner.x, y - 7.0, 32.0, 14.0),
            &format!("{t_tick}°"),
            8,
            false,
            ui.pal.text_muted,
            TextAlign::Right,
        );
        t_tick += 20;
    }

    // Collect windowed points
    let mut max_pts: Vec<PointF> = Vec::new();
    let mut min_pts: Vec<PointF> = Vec::new();
    let mut med_pts: Vec<PointF> = Vec::new();
    let mut lock_pts: Vec<PointF> = Vec::new();
    let mut last_vals: Option<(f64, f64, f64, usize, Option<f64>)> = None;

    for hp in history.iter() {
        let rel = hp.t_sec - latest_t;
        if rel < -win_s - 2.0 {
            continue;
        }
        let Some((lo, med, hi, hot_i)) = hp.core_summary() else {
            continue;
        };
        let x = ui.sf(rel_to_x(rel));
        max_pts.push(PointF { x, y: ui.sf(temp_to_y(hi)) });
        min_pts.push(PointF { x, y: ui.sf(temp_to_y(lo)) });
        med_pts.push(PointF { x, y: ui.sf(temp_to_y(med)) });
        let locked_v = state
            .locked_core
            .and_then(|idx| hp.core_temps.get(idx).map(|&v| v as f64));
        if let Some(lv) = locked_v {
            lock_pts.push(PointF { x, y: ui.sf(temp_to_y(lv)) });
        }
        last_vals = Some((lo, med, hi, hot_i, locked_v));
    }

    if max_pts.len() >= 2 {
        // Build closed polygon for Min-Max envelope band
        let mut poly = Vec::with_capacity(max_pts.len() + min_pts.len());
        poly.extend_from_slice(&max_pts);
        for p in min_pts.iter().rev() {
            poly.push(*p);
        }
        let band_color = Color::rgba(
            ui.pal.cpu_color.r,
            ui.pal.cpu_color.g,
            ui.pal.cpu_color.b,
            if ui.pal.is_dark { 58 } else { 44 },
        );
        let max_line_color = ui.pal.warn;
        let med_line_color = ui.pal.cpu_color;
        let lock_color = ui.pal.accent;
        let lw = ui.sf(cfg.chart.line_width.clamp(1.0, 2.2));

        ui.gdiplus.with_graphics(ui.hdc, |gp, g| {
            gp.fill_polygon_aa(g, &poly, band_color);
            gp.draw_lines_aa(g, &max_pts, max_line_color, lw * 0.9);
            gp.draw_lines_aa(g, &med_pts, med_line_color, lw * 1.15);
            if lock_pts.len() >= 2 {
                gp.draw_lines_aa(g, &lock_pts, lock_color, lw * 1.35);
            }
        });
    }

    // Live 0s edge labels
    if let Some((_, med, hi, hot_i, locked_v)) = last_vals {
        let ex = plot.right() + 4.0;
        let y_hi = temp_to_y(hi).clamp(plot.y + 6.0, plot.bottom() - 8.0);
        ui.text(
            RectF::new(ex, y_hi - 7.0, 62.0, 14.0),
            &format!("Max {:.0}°", hi),
            8,
            true,
            ui.pal.warn,
            TextAlign::Left,
        );
        let mut y_med = temp_to_y(med).clamp(plot.y + 6.0, plot.bottom() - 8.0);
        if (y_med - y_hi).abs() < 13.0 {
            y_med = (y_hi + 13.0).min(plot.bottom() - 7.0);
        }
        ui.text(
            RectF::new(ex, y_med - 7.0, 62.0, 14.0),
            &format!("Med {:.0}°", med),
            8,
            false,
            ui.pal.cpu_color,
            TextAlign::Left,
        );
        if let (Some(lc), Some(lv)) = (state.locked_core, locked_v) {
            let y_lk = temp_to_y(lv).clamp(plot.y + 6.0, plot.bottom() - 8.0);
            ui.text(
                RectF::new(ex, y_lk - 7.0, 62.0, 14.0),
                &format!("C{lc} {:.0}°", lv),
                8,
                true,
                ui.pal.accent,
                TextAlign::Left,
            );
        }
        let _ = hot_i;
    }

    // X-axis ticks
    for step in 0..=4 {
        let frac = step as f64 / 4.0;
        let rel = -win_s * (1.0 - frac);
        let x = rel_to_x(rel);
        let lbl = if step == 4 {
            "0s".into()
        } else {
            format!("{:.0}s", rel)
        };
        ui.text(
            RectF::new(x - 22.0, plot.bottom() + 2.0, 44.0, 14.0),
            &lbl,
            8,
            false,
            ui.pal.text_muted,
            TextAlign::Center,
        );
    }

    // Synchronized hover crosshair + HUD readout
    if let Some(hrel) = hovered_rel_s {
        let hx = rel_to_x(hrel);
        ui.line(hx, plot.y + 1.0, hx, plot.bottom() - 1.0, ui.pal.border_strong);

        let target_t = latest_t + hrel;
        if let Some(near) = history
            .iter()
            .filter(|p| !p.core_temps.is_empty())
            .min_by(|a, b| {
                (a.t_sec - target_t)
                    .abs()
                    .total_cmp(&(b.t_sec - target_t).abs())
            })
        {
            if let Some((lo, med, hi, hot_i)) = near.core_summary() {
                let hud = format!(
                    "{:.0}s  |  Min {:.0}°  Med {:.0}°  Max {:.0}° (C{})  ΔT {:.0}°",
                    near.t_sec - latest_t,
                    lo,
                    med,
                    hi,
                    hot_i,
                    hi - lo
                );
                let hud_w = 290.0;
                let hud_x = (hx + 8.0).min(plot.right() - hud_w - 4.0).max(plot.x + 4.0);
                let hud_r = RectF::new(hud_x, plot.y + 4.0, hud_w, 20.0);
                ui.fill_rect(hud_r, ui.pal.bg_panel);
                ui.stroke_rect(hud_r, ui.pal.border_strong);
                ui.text(hud_r, &hud, 8, false, ui.pal.text_primary, TextAlign::Center);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_detail_panel(
    ui: &mut UiCtx<'_>,
    r: RectF,
    hm_plot: RectF,
    snap: &TelemetrySnapshot,
    history: &TelemetryRingBuffer,
    state: &mut CoresViewState,
    latest_t: f64,
    win_s: f64,
    hovered_rel_s: Option<f64>,
    tr: &I18n,
) {
    ui.panel(r);
    let inner = r.inset(12.0);

    let title = match state.detail_mode {
        CoresDetailMode::Heatmap => &tr.sec_cores_heatmap,
        CoresDetailMode::Bars => &tr.sec_cores_bars,
    };
    ui.draw_section_heading(inner.x, inner.y + 2.0, title);

    // Top-right controls: [Heatmap | Bars] + sub-mode toggle
    let mut rx = inner.right();
    match state.detail_mode {
        CoresDetailMode::Heatmap => {
            let b_delta = RectF::new(rx - 68.0, inner.y, 68.0, 22.0);
            if ui.button(
                b_delta,
                &tr.btn_hm_delta,
                state.heatmap_mode == HeatmapColorMode::Delta,
                None,
            ) {
                state.heatmap_mode = HeatmapColorMode::Delta;
            }
            rx -= 72.0;
            let b_abs = RectF::new(rx - 68.0, inner.y, 68.0, 22.0);
            if ui.button(
                b_abs,
                &tr.btn_hm_abs,
                state.heatmap_mode == HeatmapColorMode::Absolute,
                None,
            ) {
                state.heatmap_mode = HeatmapColorMode::Absolute;
            }
            rx -= 80.0;
        }
        CoresDetailMode::Bars => {
            let b_temp = RectF::new(rx - 68.0, inner.y, 68.0, 22.0);
            if ui.button(
                b_temp,
                &tr.btn_sort_temp,
                state.sort_mode == BarsSortMode::ByTempDesc,
                None,
            ) {
                state.sort_mode = BarsSortMode::ByTempDesc;
            }
            rx -= 72.0;
            let b_idx = RectF::new(rx - 68.0, inner.y, 68.0, 22.0);
            if ui.button(
                b_idx,
                &tr.btn_sort_core,
                state.sort_mode == BarsSortMode::ByIndex,
                None,
            ) {
                state.sort_mode = BarsSortMode::ByIndex;
            }
            rx -= 80.0;
        }
    }

    let b_bars = RectF::new(rx - 74.0, inner.y, 74.0, 22.0);
    if ui.button(
        b_bars,
        &tr.tab_cores_bars,
        state.detail_mode == CoresDetailMode::Bars,
        Some(ui.pal.accent),
    ) {
        state.detail_mode = CoresDetailMode::Bars;
    }
    rx -= 78.0;
    let b_hm = RectF::new(rx - 74.0, inner.y, 74.0, 22.0);
    if ui.button(
        b_hm,
        &tr.tab_cores_heatmap,
        state.detail_mode == CoresDetailMode::Heatmap,
        Some(ui.pal.accent),
    ) {
        state.detail_mode = CoresDetailMode::Heatmap;
    }

    let core_count = snap.core_temps.len();
    if core_count == 0 {
        ui.text(
            RectF::new(inner.x, inner.y + 44.0, inner.w, 28.0),
            &tr.lbl_no_logs,
            9,
            false,
            ui.pal.text_muted,
            TextAlign::Center,
        );
        return;
    }

    match state.detail_mode {
        CoresDetailMode::Heatmap => {
            ui.fill_rect(hm_plot, ui.pal.bg_inset);
            ui.stroke_rect(hm_plot, ui.pal.border);

            let row_h = (hm_plot.h / core_count as f32).max(6.0);
            let rel_to_x = |rel_s: f64| -> f32 {
                let norm = ((rel_s + win_s) / win_s).clamp(0.0, 1.0) as f32;
                hm_plot.x + norm * hm_plot.w
            };

            // Bucket windowed history into horizontal columns (~96 columns max for crisp speed)
            let cols = (hm_plot.w / 5.0).round().clamp(32.0, 120.0) as usize;
            let col_w = hm_plot.w / cols as f32;
            let mut sum_t = vec![vec![0.0_f64; cols]; core_count];
            let mut sum_med = vec![0.0_f64; cols];
            let mut cnt = vec![0u32; cols];

            for hp in history.iter() {
                if hp.core_temps.len() != core_count {
                    continue;
                }
                let rel = hp.t_sec - latest_t;
                if rel < -win_s || rel > 0.5 {
                    continue;
                }
                let frac = ((rel + win_s) / win_s).clamp(0.0, 0.9999);
                let col = (frac * cols as f64) as usize;
                let med = hp.core_summary().map(|s| s.1).unwrap_or(50.0);
                for c in 0..core_count {
                    sum_t[c][col] += hp.core_temps[c] as f64;
                }
                sum_med[col] += med;
                cnt[col] += 1;
            }

            // Live median for right-hand delta labels
            let mut sorted = snap.core_temps.clone();
            sorted.sort_unstable();
            let live_med = sorted[sorted.len() / 2] as f64;

            for c in 0..core_count {
                let ry = hm_plot.y + c as f32 * row_h;
                let row_click_r = RectF::new(inner.x, ry, inner.w, row_h);
                let locked = state.locked_core == Some(c);

                // Draw cells for this core row
                for col in 0..cols {
                    if cnt[col] == 0 {
                        continue;
                    }
                    let avg_t = sum_t[c][col] / cnt[col] as f64;
                    let avg_med = sum_med[col] / cnt[col] as f64;
                    let color = match state.heatmap_mode {
                        HeatmapColorMode::Absolute => abs_temp_color(avg_t, ui.pal.is_dark),
                        HeatmapColorMode::Delta => delta_temp_color(avg_t - avg_med, ui.pal.is_dark),
                    };
                    let cell = RectF::new(
                        hm_plot.x + col as f32 * col_w,
                        ry + 1.0,
                        col_w + 0.6,
                        (row_h - 1.5).max(3.0),
                    );
                    ui.fill_rect(cell, color);
                }

                // Left core label
                ui.text(
                    RectF::new(inner.x, ry, 32.0, row_h),
                    &format!("C{c}"),
                    8,
                    locked,
                    if locked {
                        ui.pal.accent
                    } else {
                        ui.pal.text_secondary
                    },
                    TextAlign::Right,
                );

                // Right live temp + delta
                let t_now = snap.core_temps[c] as f64;
                let dt = t_now - live_med;
                let dt_str = if dt >= 0.5 {
                    format!("{:.0}° +{:.0}", t_now, dt)
                } else if dt <= -0.5 {
                    format!("{:.0}° {:.0}", t_now, dt)
                } else {
                    format!("{:.0}°  0", t_now)
                };
                ui.text(
                    RectF::new(hm_plot.right() + 4.0, ry, 62.0, row_h),
                    &dt_str,
                    8,
                    locked || dt >= 5.0,
                    if dt >= 6.0 {
                        ui.pal.warn
                    } else if locked {
                        ui.pal.accent
                    } else {
                        ui.pal.text_secondary
                    },
                    TextAlign::Left,
                );

                if locked {
                    ui.stroke_rect(
                        RectF::new(hm_plot.x, ry, hm_plot.w, row_h),
                        ui.pal.accent,
                    );
                }
                if ui.clicked(row_click_r) {
                    state.locked_core = if locked { None } else { Some(c) };
                }
            }

            // Synchronized hover crosshair hairline
            if let Some(hrel) = hovered_rel_s {
                let hx = rel_to_x(hrel);
                ui.line(hx, hm_plot.y + 1.0, hx, hm_plot.bottom() - 1.0, ui.pal.text_primary);
            }

            // Subtle hint at bottom
            ui.text(
                RectF::new(hm_plot.x, hm_plot.bottom() + 2.0, hm_plot.w, 14.0),
                &tr.lbl_core_click_hint,
                8,
                false,
                ui.pal.text_muted,
                TextAlign::Left,
            );
        }
        CoresDetailMode::Bars => {
            // Compute per-core window Peak Hold
            let mut peaks = vec![0u8; core_count];
            for hp in history.iter() {
                if hp.t_sec < latest_t - win_s {
                    continue;
                }
                for (c, &t) in hp.core_temps.iter().enumerate() {
                    if c < core_count && t > peaks[c] {
                        peaks[c] = t;
                    }
                }
            }
            for c in 0..core_count {
                peaks[c] = peaks[c].max(snap.core_temps[c]);
            }

            let mut sorted_t = snap.core_temps.clone();
            sorted_t.sort_unstable();
            let live_med = sorted_t[sorted_t.len() / 2] as f64;

            let mut order: Vec<usize> = (0..core_count).collect();
            if state.sort_mode == BarsSortMode::ByTempDesc {
                order.sort_by(|&a, &b| snap.core_temps[b].cmp(&snap.core_temps[a]));
            }

            let body = RectF::new(inner.x, inner.y + 30.0, inner.w, (inner.h - 32.0).max(80.0));
            let row_h = (body.h / core_count as f32).min(24.0).max(12.0);
            let bar_x = body.x + 38.0;
            let bar_w = (body.w - 38.0 - 156.0).max(100.0);

            for (row_i, &c) in order.iter().enumerate() {
                let ry = body.y + row_i as f32 * row_h;
                let row_r = RectF::new(body.x, ry, body.w, row_h);
                let locked = state.locked_core == Some(c);

                if locked || ui.hovered(row_r) {
                    ui.fill_rect(
                        row_r,
                        if locked {
                            ui.pal.accent.blend_over(
                                ui.pal.bg_panel,
                                if ui.pal.is_dark { 0.14 } else { 0.08 },
                            )
                        } else {
                            ui.pal.bg_widget_hover
                        },
                    );
                }

                ui.text(
                    RectF::new(body.x, ry, 32.0, row_h),
                    &format!("C{c}"),
                    9,
                    locked,
                    if locked {
                        ui.pal.accent
                    } else {
                        ui.pal.text_primary
                    },
                    TextAlign::Left,
                );

                // Bar background
                let track = RectF::new(bar_x, ry + (row_h - 8.0) * 0.5, bar_w, 8.0);
                ui.fill_rect(track, ui.pal.bg_inset);

                let t_now = snap.core_temps[c] as f64;
                let frac = ((t_now - 30.0) / 70.0).clamp(0.0, 1.0) as f32;
                let fill_color = abs_temp_color(t_now, ui.pal.is_dark);
                ui.fill_rect(RectF::new(track.x, track.y, track.w * frac, track.h), fill_color);

                // Peak Hold vertical tick
                let pk_frac = ((peaks[c] as f64 - 30.0) / 70.0).clamp(0.0, 1.0) as f32;
                let pk_x = track.x + track.w * pk_frac;
                ui.fill_rect(RectF::new(pk_x - 1.0, track.y - 2.0, 2.0, track.h + 4.0), ui.pal.warn);

                // Right readout: Temp, Delta, Load%
                let dt = t_now - live_med;
                let load = snap.core_loads.get(c).copied().unwrap_or(0.0);
                let dt_s = if dt >= 0.5 {
                    format!("+{:.0}°", dt)
                } else if dt <= -0.5 {
                    format!("{:.0}°", dt)
                } else {
                    " 0°".into()
                };
                ui.text(
                    RectF::new(track.right() + 8.0, ry, 86.0, row_h),
                    &format!("{:.0}°C ({dt_s})", t_now),
                    9,
                    dt >= 5.0 || locked,
                    if dt >= 6.0 {
                        ui.pal.warn
                    } else {
                        ui.pal.text_primary
                    },
                    TextAlign::Left,
                );
                ui.text(
                    RectF::new(body.right() - 56.0, ry, 56.0, row_h),
                    &format!("{load:.0}%"),
                    8,
                    false,
                    ui.pal.text_muted,
                    TextAlign::Right,
                );

                if ui.clicked(row_r) {
                    state.locked_core = if locked { None } else { Some(c) };
                }
            }
        }
    }
}
