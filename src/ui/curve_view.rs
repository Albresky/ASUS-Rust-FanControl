use crate::config::AppConfig;
use crate::core::curve::{CurvePoint, FanCurveEngine};
use crate::core::mode::ControlMode;
use crate::core::optimizer::{
    search_optimal_curve, OptimizationGoal, OptimizationResult, SmartProfile,
};
use crate::core::telemetry::TelemetrySnapshot;
use crate::i18n::I18n;
use crate::ui::canvas::{PointF, RectF, TextAlign, UiCtx};
use crate::ui::theme::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurveSubTab {
    Editor,
    SmartOptimizer,
}

pub enum CurveAction {
    None,
    ApplyAndSave,
    ActivateCurveMode,
    StartCalibration,
    CancelCalibration,
    ResetThermalLearning,
    ApplyOptimized {
        cpu_points: Vec<CurvePoint>,
        gpu_points: Option<Vec<CurvePoint>>,
    },
}

#[allow(clippy::too_many_arguments)]
pub fn render_curve_view(
    ui: &mut UiCtx<'_>,
    area: RectF,
    snap: &TelemetrySnapshot,
    profile: &SmartProfile,
    cfg: &mut AppConfig,
    sub_tab: &mut CurveSubTab,
    selected_channel: &mut usize,
    opt_goal: &mut OptimizationGoal,
    opt_preview: &mut Option<(OptimizationResult, Option<OptimizationResult>)>,
    tr: &I18n,
) -> CurveAction {
    // Sub-tab bar: [ 手动编辑 ] | [ 智能寻优 ]
    if ui.underline_tab(
        RectF::new(area.x, area.y, 102.0, 26.0),
        &tr.tab_curve_edit,
        *sub_tab == CurveSubTab::Editor,
    ) {
        *sub_tab = CurveSubTab::Editor;
    }
    if ui.underline_tab(
        RectF::new(area.x + 106.0, area.y, 114.0, 26.0),
        &tr.tab_curve_smart,
        *sub_tab == CurveSubTab::SmartOptimizer,
    ) {
        *sub_tab = CurveSubTab::SmartOptimizer;
        if opt_preview.is_none() {
            let main_res = search_optimal_curve(
                profile,
                *opt_goal,
                cfg.curve.min_pwm_pct,
                cfg.curve.max_pwm_pct,
                false,
            );
            let gpu_res = if cfg.curve.separate_cpu_gpu {
                Some(search_optimal_curve(
                    profile,
                    *opt_goal,
                    cfg.curve.min_pwm_pct,
                    cfg.curve.max_pwm_pct,
                    true,
                ))
            } else {
                None
            };
            *opt_preview = Some((main_res, gpu_res));
        }
    }

    let body = RectF::new(area.x, area.y + 34.0, area.w, (area.h - 34.0).max(260.0));

    if *sub_tab == CurveSubTab::SmartOptimizer {
        return render_smart_optimizer_view(
            ui,
            body,
            snap,
            profile,
            cfg,
            selected_channel,
            opt_goal,
            opt_preview,
            tr,
        );
    }

    let mut action = CurveAction::None;
    let gap = 10.0;
    let separate = cfg.curve.separate_cpu_gpu;
    let is_gpu_ch = separate && *selected_channel == 1;

    let chart_h = 236.0;
    let chart_card = RectF::new(body.x, body.y, body.w, chart_h);
    let table_card = RectF::new(
        body.x,
        body.y + chart_h + gap,
        body.w,
        (body.h - chart_h - gap).max(150.0),
    );

    // 1. Curve Editor Chart Card
    ui.panel(chart_card);
    let inner = chart_card.inset(12.0);

    ui.draw_section_heading(inner.x, inner.y + 2.0, &tr.sec_fan_curve);

    // Channel selector when in Scheme 2 (CPU / GPU Independent)
    if separate {
        let cpu_r = RectF::new(inner.x + 110.0, inner.y, 78.0, 24.0);
        let gpu_r = RectF::new(inner.x + 194.0, inner.y, 78.0, 24.0);
        if ui.button(cpu_r, &tr.tab_curve_cpu, !is_gpu_ch, if !is_gpu_ch { Some(ui.pal.cpu_color) } else { None }) {
            *selected_channel = 0;
        }
        if ui.button(gpu_r, &tr.tab_curve_gpu, is_gpu_ch, if is_gpu_ch { Some(ui.pal.gpu_color) } else { None }) {
            *selected_channel = 1;
        }
    }

    let is_curve = snap.active_mode == ControlMode::FanCurve;
    let act_r = RectF::new(inner.right() - 88.0, inner.y, 88.0, 24.0);
    if ui.button(
        act_r,
        if is_curve {
            &tr.btn_curve_active
        } else {
            &tr.btn_curve_enable
        },
        is_curve,
        Some(if is_curve { ui.pal.ok } else { ui.pal.accent }),
    ) && !is_curve
    {
        action = CurveAction::ActivateCurveMode;
    }

    // Active points slice for either linked or independent CPU/GPU curve
    let min_pwm = cfg.curve.min_pwm_pct;
    let max_pwm = cfg.curve.max_pwm_pct;
    let failsafe_en = cfg.safety.failsafe_enabled;
    let failsafe_temp = cfg.safety.failsafe_temp_c;
    let active_pts: &mut Vec<CurvePoint> = if !separate {
        &mut cfg.curve.points
    } else if is_gpu_ch {
        &mut cfg.curve.gpu_points
    } else {
        &mut cfg.curve.cpu_points
    };

    // Scheme preset buttons with active border & text highlighting
    let quiet_pts = CurvePoint::preset_quiet();
    let bal_pts = CurvePoint::preset_balanced();
    let agg_pts = CurvePoint::preset_aggressive();
    let schemes: [(&str, Vec<CurvePoint>, f32); 3] = [
        (&tr.scheme_aggressive, agg_pts, 74.0),
        (&tr.scheme_balanced, bal_pts, 68.0),
        (&tr.scheme_quiet, quiet_pts, 62.0),
    ];

    let mut rx = inner.right() - 96.0;
    for (label, pts, bw) in schemes {
        let is_active = *active_pts == pts;
        let br = RectF::new(rx - bw, inner.y, bw, 24.0);
        if ui.button(br, label, is_active, None) {
            *active_pts = pts;
            action = CurveAction::ApplyAndSave;
        }
        rx -= bw + 6.0;
    }

    // Plot area (30..100 C x 0..100%)
    let plot_outer = RectF::new(inner.x, inner.y + 32.0, inner.w, inner.h - 32.0);
    let pad_l = 36.0;
    let pad_r = 12.0;
    let pad_t = 14.0;
    let pad_b = 20.0;
    let plot = RectF::new(
        plot_outer.x + pad_l,
        plot_outer.y + pad_t,
        (plot_outer.w - pad_l - pad_r).max(40.0),
        (plot_outer.h - pad_t - pad_b).max(40.0),
    );

    ui.fill_rect(plot, ui.pal.bg_inset);
    ui.stroke_rect(plot, ui.pal.border);

    let t_to_x = |t: f64| -> f32 { plot.x + (((t - 30.0) / 70.0).clamp(0.0, 1.0) as f32) * plot.w };
    let p_to_y = |p: f64| -> f32 { plot.bottom() - ((p / 100.0).clamp(0.0, 1.0) as f32) * plot.h };

    // Gridlines
    for pct in (0..=100).step_by(10) {
        let y = p_to_y(pct as f64);
        let major = pct % 20 == 0;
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
        if major {
            ui.text(
                RectF::new(plot_outer.x, y - 8.0, pad_l - 4.0, 16.0),
                &format!("{pct}%"),
                8,
                false,
                ui.pal.text_muted,
                TextAlign::Right,
            );
        }
    }
    for deg in (30..=100).step_by(10) {
        let x = t_to_x(deg as f64);
        if deg > 30 && deg < 100 {
            ui.line(x, plot.y + 1.0, x, plot.bottom() - 1.0, ui.pal.grid_major);
        }
        ui.text(
            RectF::new(x - 18.0, plot.bottom() + 2.0, 36.0, 16.0),
            &format!("{deg}°"),
            8,
            false,
            ui.pal.text_muted,
            TextAlign::Center,
        );
    }

    // Direct mouse-drag on curve control nodes
    let mut dragged = false;
    for i in 0..active_pts.len() {
        let drag_id = 300 + i as u32;
        let nx = t_to_x(active_pts[i].temp as f64);
        let ny = p_to_y(active_pts[i].pwm as f64);
        let hit = RectF::new(nx - 9.0, ny - 9.0, 18.0, 18.0);
        if ui.input.clicked && hit.contains(ui.input.mouse_x, ui.input.mouse_y) {
            ui.input.active_id = Some(drag_id);
        }
        if ui.input.active_id == Some(drag_id) && ui.input.mouse_down {
            let new_t = (30.0 + ((ui.input.mouse_x - plot.x) / plot.w).clamp(0.0, 1.0) * 70.0)
                .round() as u8;
            let new_p = (((plot.bottom() - ui.input.mouse_y) / plot.h).clamp(0.0, 1.0) * 100.0)
                .round() as u8;
            let min_t = if i > 0 {
                active_pts[i - 1].temp.saturating_add(2)
            } else {
                30
            };
            let max_t = if i + 1 < active_pts.len() {
                active_pts[i + 1].temp.saturating_sub(2)
            } else {
                100
            };
            let clamped_t = new_t.clamp(min_t, max_t);
            let clamped_p = new_p.clamp(min_pwm, max_pwm);
            if active_pts[i].temp != clamped_t || active_pts[i].pwm != clamped_p {
                active_pts[i].temp = clamped_t;
                active_pts[i].pwm = clamped_p;
                dragged = true;
            }
        }
    }
    if dragged {
        action = CurveAction::ApplyAndSave;
    }

    // Polyline + guides + live operating point
    let mut poly = Vec::with_capacity(active_pts.len() + 2);
    if let Some(first) = active_pts.first() {
        poly.push(PointF {
            x: ui.sf(t_to_x(30.0)),
            y: ui.sf(p_to_y(first.pwm as f64)),
        });
    }
    for p in active_pts.iter() {
        poly.push(PointF {
            x: ui.sf(t_to_x(p.temp as f64)),
            y: ui.sf(p_to_y(p.pwm as f64)),
        });
    }
    if let Some(last) = active_pts.last() {
        poly.push(PointF {
            x: ui.sf(t_to_x(100.0)),
            y: ui.sf(p_to_y(last.pwm as f64)),
        });
    }

    let live_temp = if separate {
        if is_gpu_ch {
            snap.curve_gpu_smooth_temp.or_else(|| snap.gpu_temp.map(|v| v as f64))
        } else {
            snap.curve_smooth_temp.or_else(|| snap.cpu_temp.map(|v| v as f64))
        }
    } else {
        snap.curve_smooth_temp.or_else(|| match (snap.cpu_temp, snap.gpu_temp) {
            (Some(c), Some(g)) => Some(c.max(g) as f64),
            (Some(c), None) => Some(c as f64),
            (None, Some(g)) => Some(g as f64),
            (None, None) => None,
        })
    };
    let live_y_val = live_temp.map(|t| {
        let active_out = if is_gpu_ch {
            snap.curve_gpu_output_pwm
        } else {
            snap.curve_output_pwm
        };
        active_out
            .map(|v| v as f64)
            .unwrap_or_else(|| FanCurveEngine::evaluate_piecewise(active_pts, t))
    });

    let failsafe_x = ui.sf(t_to_x(failsafe_temp as f64));
    let min_pwm_y = ui.sf(p_to_y(min_pwm as f64));
    let accent = if separate {
        if is_gpu_ch {
            ui.pal.gpu_color
        } else {
            ui.pal.cpu_color
        }
    } else {
        ui.pal.accent
    };
    let accent2 = ui.pal.accent_secondary;
    let crit = Color::rgba(ui.pal.crit.r, ui.pal.crit.g, ui.pal.crit.b, 180);
    let muted = Color::rgba(ui.pal.text_muted.r, ui.pal.text_muted.g, ui.pal.text_muted.b, 120);

    ui.gdiplus.with_graphics(ui.hdc, |gp, g| {
        if failsafe_en {
            gp.draw_line_aa(
                g,
                failsafe_x,
                ui.sf(plot.y + 1.0),
                failsafe_x,
                ui.sf(plot.bottom() - 1.0),
                crit,
                ui.sf(1.1),
                1,
            );
        }
        gp.draw_line_aa(
            g,
            ui.sf(plot.x + 1.0),
            min_pwm_y,
            ui.sf(plot.right() - 1.0),
            min_pwm_y,
            muted,
            ui.sf(1.0),
            2,
        );
        gp.draw_lines_aa(g, &poly, accent, ui.sf(1.8));

        if let (Some(t), Some(y_val)) = (live_temp, live_y_val) {
            let lx = ui.sf(t_to_x(t));
            let ly = ui.sf(p_to_y(y_val));
            gp.draw_line_aa(
                g,
                lx,
                ui.sf(plot.y + 1.0),
                lx,
                ui.sf(plot.bottom() - 1.0),
                Color::rgba(accent2.r, accent2.g, accent2.b, 140),
                ui.sf(1.0),
                1,
            );
            let d = ui.sf(5.0);
            let diamond = [
                PointF { x: lx, y: ly - d },
                PointF { x: lx + d, y: ly },
                PointF { x: lx, y: ly + d },
                PointF { x: lx - d, y: ly },
            ];
            gp.fill_polygon_aa(g, &diamond, accent2);
        }
    });

    // Square node handles + temperature label next to every control point
    for (i, p) in active_pts.iter().enumerate() {
        let nx = t_to_x(p.temp as f64);
        let ny = p_to_y(p.pwm as f64);
        let nr = RectF::new(nx - 4.0, ny - 4.0, 8.0, 8.0);
        let active = ui.input.active_id == Some(300 + i as u32);
        ui.fill_rect(nr, if active { ui.pal.accent } else { ui.pal.bg_panel });
        ui.stroke_rect(nr, if active { ui.pal.accent } else { ui.pal.text_primary });

        // Place node temp label neatly above (or below if near top edge)
        let lbl_y = if ny - 18.0 < plot.y + 2.0 {
            ny + 6.0
        } else {
            ny - 18.0
        };
        let lbl_x = (nx - 18.0).clamp(plot.x + 2.0, plot.right() - 36.0);
        ui.text(
            RectF::new(lbl_x, lbl_y, 36.0, 14.0),
            &format!("{}°", p.temp),
            8,
            active,
            if active {
                ui.pal.accent
            } else {
                ui.pal.text_secondary
            },
            TextAlign::Center,
        );
    }

    // Live operating point temperature badge beside the moving diamond
    if let (Some(t), Some(y_val)) = (live_temp, live_y_val) {
        let lx = t_to_x(t);
        let ly = p_to_y(y_val);
        let tag_w = 50.0;
        let tag_h = 16.0;
        let tx = if lx + 8.0 + tag_w > plot.right() - 2.0 {
            lx - tag_w - 8.0
        } else {
            lx + 8.0
        };
        let ty = (ly + 6.0).min(plot.bottom() - tag_h - 2.0);
        let tag_r = RectF::new(tx, ty, tag_w, tag_h);
        ui.fill_rect(tag_r, ui.pal.bg_panel);
        ui.stroke_rect(tag_r, ui.pal.accent_secondary);
        ui.text(
            tag_r,
            &format!("{t:.0}°C"),
            8,
            true,
            ui.pal.accent_secondary,
            TextAlign::Center,
        );
    }

    // 2. Node Parameter Table Card
    ui.panel(table_card);
    let tinner = table_card.inset(12.0);
    ui.draw_section_heading(tinner.x, tinner.y + 2.0, &tr.sec_node_params);

    let can_add = active_pts.len() < 8;
    let add_r = RectF::new(tinner.right() - 26.0, tinner.y, 26.0, 24.0);
    if can_add {
        let hov = ui.hovered(add_r);
        let bg = if hov {
            ui.pal.accent.blend_over(
                ui.pal.bg_panel,
                if ui.pal.is_dark { 0.18 } else { 0.10 },
            )
        } else {
            ui.pal.bg_widget
        };
        let fg = if hov {
            ui.pal.accent
        } else {
            ui.pal.text_primary
        };
        ui.fill_rect(add_r, bg);
        ui.stroke_rect(add_r, if hov { ui.pal.accent } else { ui.pal.border });
        // Crisp '+' vector icon
        let cx = add_r.x + add_r.w * 0.5;
        let cy = add_r.y + add_r.h * 0.5;
        ui.fill_rect(RectF::new(cx - 5.0, cy - 0.8, 10.0, 1.6), fg);
        ui.fill_rect(RectF::new(cx - 0.8, cy - 5.0, 1.6, 10.0), fg);
        if hov {
            ui.pending_tooltip = Some((add_r.x - 72.0, add_r.bottom() + 4.0, tr.btn_add_node.clone()));
        }
        if ui.clicked(add_r) {
            let last = active_pts
                .last()
                .copied()
                .unwrap_or(CurvePoint::new(80, 80));
            let nt = last.temp.saturating_add(5).min(98);
            let np = last.pwm.saturating_add(8).min(max_pwm);
            active_pts.push(CurvePoint::new(nt, np));
            active_pts.sort_by_key(|p| p.temp);
            action = CurveAction::ApplyAndSave;
        }
    }

    let hdr_y = tinner.y + 30.0;
    ui.text(RectF::new(tinner.x, hdr_y, 50.0, 20.0), &tr.col_node, 8, false, ui.pal.text_muted, TextAlign::Left);
    ui.text(RectF::new(tinner.x + 65.0, hdr_y, 120.0, 20.0), &tr.col_temp, 8, false, ui.pal.text_muted, TextAlign::Left);
    ui.text(RectF::new(tinner.x + 210.0, hdr_y, 120.0, 20.0), &tr.col_speed, 8, false, ui.pal.text_muted, TextAlign::Left);
    ui.text(RectF::new(tinner.x + 355.0, hdr_y, 60.0, 20.0), &tr.col_action, 8, false, ui.pal.text_muted, TextAlign::Left);

    let mut remove_idx = None;
    let mut modified = false;
    let len = active_pts.len();

    for (i, pt) in active_pts.iter_mut().enumerate() {
        let ry = hdr_y + 22.0 + i as f32 * 26.0;
        if ry + 22.0 > tinner.bottom() {
            break;
        }
        ui.text(
            RectF::new(tinner.x, ry, 50.0, 22.0),
            &format!("P{}", i + 1),
            9,
            true,
            accent,
            TextAlign::Left,
        );
        if ui.stepper_u8(
            RectF::new(tinner.x + 65.0, ry, 114.0, 22.0),
            &mut pt.temp,
            30,
            100,
            1,
            " °C",
        ) {
            modified = true;
        }
        if ui.stepper_u8(
            RectF::new(tinner.x + 210.0, ry, 114.0, 22.0),
            &mut pt.pwm,
            min_pwm,
            max_pwm,
            2,
            " %",
        ) {
            modified = true;
        }
        if len > 2 {
            let del_r = RectF::new(tinner.x + 355.0, ry, 26.0, 22.0);
            let hov = ui.hovered(del_r);
            let bg = if hov {
                ui.pal.crit.blend_over(
                    ui.pal.bg_panel,
                    if ui.pal.is_dark { 0.22 } else { 0.12 },
                )
            } else {
                ui.pal.bg_widget
            };
            let fg = if hov {
                ui.pal.crit
            } else {
                ui.pal.text_secondary
            };
            ui.fill_rect(del_r, bg);
            ui.stroke_rect(del_r, if hov { ui.pal.crit } else { ui.pal.border });
            // Crisp '-' minus icon
            let cx = del_r.x + del_r.w * 0.5;
            let cy = del_r.y + del_r.h * 0.5;
            ui.fill_rect(RectF::new(cx - 5.0, cy - 0.8, 10.0, 1.6), fg);
            if hov {
                ui.pending_tooltip = Some((del_r.right() + 6.0, del_r.y, tr.btn_delete.clone()));
            }
            if ui.clicked(del_r) {
                remove_idx = Some(i);
            }
        }
    }

    if let Some(idx) = remove_idx {
        active_pts.remove(idx);
        modified = true;
    }
    if modified {
        active_pts.sort_by_key(|p| p.temp);
        action = CurveAction::ApplyAndSave;
    }

    action
}

#[allow(clippy::too_many_arguments)]
fn render_smart_optimizer_view(
    ui: &mut UiCtx<'_>,
    area: RectF,
    snap: &TelemetrySnapshot,
    profile: &SmartProfile,
    cfg: &AppConfig,
    selected_channel: &mut usize,
    opt_goal: &mut OptimizationGoal,
    opt_preview: &mut Option<(OptimizationResult, Option<OptimizationResult>)>,
    tr: &I18n,
) -> CurveAction {
    let mut action = CurveAction::None;
    let gap = 10.0;
    let top_h = 114.0;
    let half_w = (area.w - gap) * 0.5;

    let calib_card = RectF::new(area.x, area.y, half_w, top_h);
    let learn_card = RectF::new(area.x + half_w + gap, area.y, half_w, top_h);
    let search_card = RectF::new(
        area.x,
        area.y + top_h + gap,
        area.w,
        (area.h - top_h - gap).max(200.0),
    );

    // 1. Phase 1: Hardware Fan Calibration Card
    ui.panel(calib_card);
    let ci = calib_card.inset(12.0);
    ui.draw_section_heading(ci.x, ci.y + 1.0, &tr.sec_smart_calib);

    if snap.calibrating {
        let cancel_r = RectF::new(ci.right() - 78.0, ci.y, 78.0, 22.0);
        if ui.button(cancel_r, &tr.btn_cancel_calib, true, Some(ui.pal.crit)) {
            action = CurveAction::CancelCalibration;
        }
        ui.text(
            RectF::new(ci.x, ci.y + 32.0, ci.w, 20.0),
            &format!(
                "{} · {}% PWM ({:.0}%)",
                tr.lbl_calib_running,
                snap.calib_step_pwm,
                snap.calib_progress * 100.0
            ),
            9,
            false,
            ui.pal.accent,
            TextAlign::Left,
        );
        ui.draw_telemetry_bar(
            RectF::new(ci.x, ci.y + 62.0, ci.w, 4.0),
            snap.calib_progress,
            ui.pal.cpu_color,
            ui.pal.accent,
        );
    } else {
        let start_r = RectF::new(ci.right() - 96.0, ci.y, 96.0, 22.0);
        if ui.button(start_r, &tr.btn_start_calib, false, Some(ui.pal.accent)) {
            action = CurveAction::StartCalibration;
        }
        if profile.hardware.calibrated {
            ui.text(
                RectF::new(ci.x, ci.y + 32.0, ci.w, 18.0),
                &format!(
                    "Spin-up: {}% / {}%   |   Knee: {}%",
                    profile.hardware.cpu_spinup_pwm,
                    profile.hardware.gpu_spinup_pwm,
                    profile.hardware.efficiency_knee_pwm
                ),
                8,
                false,
                ui.pal.text_primary,
                TextAlign::Left,
            );
            ui.text(
                RectF::new(ci.x, ci.y + 54.0, ci.w, 18.0),
                &format!(
                    "Max RPM: CPU {} / GPU {}",
                    profile.hardware.cpu_max_rpm, profile.hardware.gpu_max_rpm
                ),
                8,
                false,
                ui.pal.text_secondary,
                TextAlign::Left,
            );
        } else {
            ui.text(
                RectF::new(ci.x, ci.y + 36.0, ci.w, 36.0),
                &tr.lbl_calib_uncalibrated,
                8,
                false,
                ui.pal.text_muted,
                TextAlign::Left,
            );
        }
    }

    // 2. Phase 2: Passive Online Thermal Learning Card
    ui.panel(learn_card);
    let li = learn_card.inset(12.0);
    ui.draw_section_heading(li.x, li.y + 1.0, &tr.sec_smart_learn);
    let reset_r = RectF::new(li.right() - 78.0, li.y, 78.0, 22.0);
    if ui.button(reset_r, &tr.btn_reset_learn, false, None) {
        action = CurveAction::ResetThermalLearning;
    }

    let p90_c = profile
        .thermal
        .p90_temp(false)
        .map(|v| format!("{v}°"))
        .unwrap_or_else(|| "--".into());
    let p90_g = profile
        .thermal
        .p90_temp(true)
        .map(|v| format!("{v}°"))
        .unwrap_or_else(|| "--".into());
    ui.text(
        RectF::new(li.x, li.y + 32.0, li.w, 18.0),
        &format!(
            "Samples: {}   |   Idle: {:.0}° / {:.0}°",
            profile.thermal.total_samples,
            profile.thermal.idle_cpu_ema,
            profile.thermal.idle_gpu_ema
        ),
        8,
        false,
        ui.pal.text_primary,
        TextAlign::Left,
    );
    ui.text(
        RectF::new(li.x, li.y + 54.0, li.w, 18.0),
        &format!(
            "P90: CPU {p90_c} / GPU {p90_g}   |   High-Temp: {}",
            profile.thermal.throttle_events_cpu + profile.thermal.throttle_events_gpu
        ),
        8,
        false,
        ui.pal.text_secondary,
        TextAlign::Left,
    );

    // 3. Heuristic Search & Comparison Preview Card
    ui.panel(search_card);
    let si = search_card.inset(12.0);
    ui.draw_section_heading(si.x, si.y + 2.0, &tr.sec_smart_search);

    let separate = cfg.curve.separate_cpu_gpu;
    let is_gpu_ch = separate && *selected_channel == 1;

    // Goal selector + Search + Apply buttons
    let mut recompute = false;
    let goals = [
        (OptimizationGoal::Silent, tr.goal_silent.as_str(), 68.0),
        (OptimizationGoal::Balanced, tr.goal_balanced.as_str(), 68.0),
        (OptimizationGoal::Cool, tr.goal_cool.as_str(), 68.0),
    ];
    let mut gx = si.x;
    let gy = si.y + 28.0;
    ui.text(
        RectF::new(gx, gy, 64.0, 24.0),
        &tr.lbl_opt_goal,
        9,
        false,
        ui.pal.text_muted,
        TextAlign::Left,
    );
    gx += 68.0;
    for (g, lbl, bw) in goals {
        if ui.button(RectF::new(gx, gy, bw, 24.0), lbl, *opt_goal == g, None) && *opt_goal != g {
            *opt_goal = g;
            recompute = true;
        }
        gx += bw + 6.0;
    }

    if separate {
        gx += 8.0;
        if ui.button(
            RectF::new(gx, gy, 72.0, 24.0),
            &tr.tab_curve_cpu,
            !is_gpu_ch,
            if !is_gpu_ch { Some(ui.pal.cpu_color) } else { None },
        ) {
            *selected_channel = 0;
        }
        gx += 76.0;
        if ui.button(
            RectF::new(gx, gy, 72.0, 24.0),
            &tr.tab_curve_gpu,
            is_gpu_ch,
            if is_gpu_ch { Some(ui.pal.gpu_color) } else { None },
        ) {
            *selected_channel = 1;
        }
    }

    let apply_r = RectF::new(si.right() - 94.0, gy, 94.0, 24.0);
    let run_r = RectF::new(apply_r.x - 102.0, gy, 96.0, 24.0);
    if ui.button(run_r, &tr.btn_run_search, false, None) {
        recompute = true;
    }

    if recompute || opt_preview.is_none() {
        let main_res = search_optimal_curve(
            profile,
            *opt_goal,
            cfg.curve.min_pwm_pct,
            cfg.curve.max_pwm_pct,
            false,
        );
        let gpu_res = if separate {
            Some(search_optimal_curve(
                profile,
                *opt_goal,
                cfg.curve.min_pwm_pct,
                cfg.curve.max_pwm_pct,
                true,
            ))
        } else {
            None
        };
        *opt_preview = Some((main_res, gpu_res));
    }

    if ui.button(apply_r, &tr.btn_apply_opt, true, Some(ui.pal.accent)) {
        if let Some((main_res, gpu_res)) = opt_preview.as_ref() {
            action = CurveAction::ApplyOptimized {
                cpu_points: main_res.points.clone(),
                gpu_points: gpu_res.as_ref().map(|r| r.points.clone()),
            };
        }
    }

    // Score & legend bar
    let bar_y = gy + 30.0;
    if let Some((main_res, gpu_res)) = opt_preview.as_ref() {
        let shown_res = if is_gpu_ch {
            gpu_res.as_ref().unwrap_or(main_res)
        } else {
            main_res
        };
        ui.text(
            RectF::new(si.x, bar_y, 260.0, 18.0),
            &format!(
                "{} {}/100    {} {}/100",
                tr.lbl_score_quiet, shown_res.quiet_score, tr.lbl_score_cool, shown_res.cooling_score
            ),
            8,
            true,
            ui.pal.text_secondary,
            TextAlign::Left,
        );
        ui.text(
            RectF::new(si.right() - 210.0, bar_y, 210.0, 18.0),
            &format!("--- {}     ━━ {}", tr.lbl_legend_cur, tr.lbl_legend_rec),
            8,
            false,
            ui.pal.text_muted,
            TextAlign::Right,
        );

        // Comparison plot (Current dashed vs Recommended solid)
        let plot_outer = RectF::new(si.x, bar_y + 22.0, si.w, (si.bottom() - bar_y - 22.0).max(100.0));
        let pad_l = 36.0;
        let pad_r = 12.0;
        let pad_t = 14.0;
        let pad_b = 20.0;
        let plot = RectF::new(
            plot_outer.x + pad_l,
            plot_outer.y + pad_t,
            (plot_outer.w - pad_l - pad_r).max(40.0),
            (plot_outer.h - pad_t - pad_b).max(40.0),
        );
        ui.fill_rect(plot, ui.pal.bg_inset);
        ui.stroke_rect(plot, ui.pal.border);

        let t_to_x = |t: f64| -> f32 { plot.x + (((t - 30.0) / 70.0).clamp(0.0, 1.0) as f32) * plot.w };
        let p_to_y = |p: f64| -> f32 { plot.bottom() - ((p / 100.0).clamp(0.0, 1.0) as f32) * plot.h };

        for pct in (0..=100).step_by(20) {
            let y = p_to_y(pct as f64);
            ui.line(plot.x + 1.0, y, plot.right() - 1.0, y, ui.pal.grid_major);
            ui.text(
                RectF::new(plot_outer.x, y - 8.0, pad_l - 4.0, 16.0),
                &format!("{pct}%"),
                8,
                false,
                ui.pal.text_muted,
                TextAlign::Right,
            );
        }
        for deg in (30..=100).step_by(10) {
            let x = t_to_x(deg as f64);
            if deg > 30 && deg < 100 {
                ui.line(x, plot.y + 1.0, x, plot.bottom() - 1.0, ui.pal.grid_major);
            }
            ui.text(
                RectF::new(x - 18.0, plot.bottom() + 2.0, 36.0, 16.0),
                &format!("{deg}°"),
                8,
                false,
                ui.pal.text_muted,
                TextAlign::Center,
            );
        }

        let cur_pts = if !separate {
            &cfg.curve.points
        } else if is_gpu_ch {
            &cfg.curve.gpu_points
        } else {
            &cfg.curve.cpu_points
        };

        let build_poly = |pts: &[CurvePoint]| -> Vec<PointF> {
            let mut v = Vec::with_capacity(pts.len() + 2);
            if let Some(f) = pts.first() {
                v.push(PointF {
                    x: ui.sf(t_to_x(30.0)),
                    y: ui.sf(p_to_y(f.pwm as f64)),
                });
            }
            for p in pts {
                v.push(PointF {
                    x: ui.sf(t_to_x(p.temp as f64)),
                    y: ui.sf(p_to_y(p.pwm as f64)),
                });
            }
            if let Some(l) = pts.last() {
                v.push(PointF {
                    x: ui.sf(t_to_x(100.0)),
                    y: ui.sf(p_to_y(l.pwm as f64)),
                });
            }
            v
        };

        let cur_poly = build_poly(cur_pts);
        let rec_poly = build_poly(&shown_res.points);
        let rec_col = if separate {
            if is_gpu_ch { ui.pal.gpu_color } else { ui.pal.cpu_color }
        } else {
            ui.pal.accent
        };
        let cur_col = Color::rgba(ui.pal.text_muted.r, ui.pal.text_muted.g, ui.pal.text_muted.b, 170);

        ui.gdiplus.with_graphics(ui.hdc, |gp, g| {
            for w in cur_poly.windows(2) {
                gp.draw_line_aa(g, w[0].x, w[0].y, w[1].x, w[1].y, cur_col, ui.sf(1.2), 1);
            }
            gp.draw_lines_aa(g, &rec_poly, rec_col, ui.sf(2.0));
        });

        for p in &shown_res.points {
            let nx = t_to_x(p.temp as f64);
            let ny = p_to_y(p.pwm as f64);
            ui.fill_rect(RectF::new(nx - 3.5, ny - 3.5, 7.0, 7.0), rec_col);
            let ly = if ny - 18.0 < plot.y + 2.0 { ny + 6.0 } else { ny - 18.0 };
            let lx = (nx - 22.0).clamp(plot.x + 2.0, plot.right() - 44.0);
            ui.text(
                RectF::new(lx, ly, 44.0, 14.0),
                &format!("{}°/{}%", p.temp, p.pwm),
                8,
                false,
                ui.pal.text_primary,
                TextAlign::Center,
            );
        }
    }

    action
}
