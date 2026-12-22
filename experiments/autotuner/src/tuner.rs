use std::fmt::Write as _;
use serde::{Deserialize, Serialize};

use crate::controller::DualControllerParams;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SampleRow {
    pub elapsed_s: f64,
    pub scenario: String,
    pub cpu_temp: u8,
    pub gpu_temp: u8,
    pub cpu_rpm: u32,
    pub gpu_rpm: u32,
    pub cpu_pwm: u8,
    pub gpu_pwm: u8,
    pub cpu_load_pct: f32,
    pub gpu_power_w: f32,
    pub cpu_eff_temp: f64,
    pub gpu_eff_temp: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenarioMetrics {
    pub scenario: String,
    pub samples: usize,
    pub cpu_mean: f64,
    pub cpu_p95: f64,
    pub cpu_max: u8,
    pub cpu_std: f64,
    pub cpu_throttle_pct: f64,
    pub gpu_mean: f64,
    pub gpu_p95: f64,
    pub gpu_max: u8,
    pub gpu_std: f64,
    pub gpu_power_mean_w: f64,
    pub cpu_rpm_mean: f64,
    pub gpu_rpm_mean: f64,
    pub acoustic_index: f64,
    pub rpm_jitter_per_s: f64,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoundEvaluation {
    pub round: usize,
    pub name: String,
    pub params: DualControllerParams,
    pub scenarios: Vec<ScenarioMetrics>,
    pub total_score: f64,
    pub adjustments: Vec<String>,
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn mean_and_std(vals: &[f64]) -> (f64, f64) {
    if vals.is_empty() {
        return (0.0, 0.0);
    }
    let n = vals.len() as f64;
    let mean = vals.iter().sum::<f64>() / n;
    let var = vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n;
    (mean, var.sqrt())
}

pub fn evaluate_scenario(scenario: &str, rows: &[SampleRow]) -> ScenarioMetrics {
    let n = rows.len().max(1);
    let cpu_vals: Vec<f64> = rows.iter().map(|r| r.cpu_temp as f64).collect();
    let gpu_vals: Vec<f64> = rows.iter().map(|r| r.gpu_temp as f64).collect();
    let mut cpu_sorted = cpu_vals.clone();
    cpu_sorted.sort_by(|a, b| a.total_cmp(b));
    let mut gpu_sorted = gpu_vals.clone();
    gpu_sorted.sort_by(|a, b| a.total_cmp(b));

    let (cpu_mean, cpu_std) = mean_and_std(&cpu_vals);
    let (gpu_mean, gpu_std) = mean_and_std(&gpu_vals);
    let cpu_p95 = percentile(&cpu_sorted, 0.95);
    let gpu_p95 = percentile(&gpu_sorted, 0.95);
    let cpu_max = rows.iter().map(|r| r.cpu_temp).max().unwrap_or(0);
    let gpu_max = rows.iter().map(|r| r.gpu_temp).max().unwrap_or(0);
    let cpu_throttle_pct =
        rows.iter().filter(|r| r.cpu_temp >= 90).count() as f64 / n as f64 * 100.0;
    let gpu_power_mean_w =
        rows.iter().map(|r| r.gpu_power_w as f64).sum::<f64>() / n as f64;
    let cpu_rpm_mean = rows.iter().map(|r| r.cpu_rpm as f64).sum::<f64>() / n as f64;
    let gpu_rpm_mean = rows.iter().map(|r| r.gpu_rpm as f64).sum::<f64>() / n as f64;

    // Aerodynamic noise scales ~ RPM^5; normalized to 0..100 at 6000 RPM
    let acoustic_index = rows
        .iter()
        .map(|r| {
            let c = (r.cpu_rpm as f64 / 6000.0).powi(5);
            let g = (r.gpu_rpm as f64 / 6000.0).powi(5);
            (c + g) * 50.0
        })
        .sum::<f64>()
        / n as f64;

    // Fan hunting / jitter: mean |dRPM/dt| across both fans
    let mut jitter_sum = 0.0;
    let mut jitter_cnt = 0usize;
    for w in rows.windows(2) {
        let dt = (w[1].elapsed_s - w[0].elapsed_s).max(0.1);
        let dc = (w[1].cpu_rpm as f64 - w[0].cpu_rpm as f64).abs() / dt;
        let dg = (w[1].gpu_rpm as f64 - w[0].gpu_rpm as f64).abs() / dt;
        jitter_sum += (dc + dg) * 0.5;
        jitter_cnt += 1;
    }
    let rpm_jitter_per_s = if jitter_cnt > 0 {
        jitter_sum / jitter_cnt as f64
    } else {
        0.0
    };

    // Scenario-aware composite loss (lower is better)
    let score = match scenario {
        "P01_Idle_Desktop" | "P02_Web_MicroSpikes" | "P03_Video_LightGPU" => {
            // High-frequency daily light workloads: ultra-low noise & zero fan hunting are paramount
            (cpu_p95 - 86.0).max(0.0) * 1.8
                + (gpu_p95 - 68.0).max(0.0) * 2.5
                + cpu_throttle_pct * 0.25
                + acoustic_index * 2.2
                + (rpm_jitter_per_s / 100.0) * 4.5
        }
        "S1_CPU_Burst" | "P04_IDE_Compile_Bursts" => {
            // Burst workload: prioritize low acoustic + low fan hunting + prevent >93C runaway
            (cpu_p95 - 88.0).max(0.0) * 2.5
                + cpu_throttle_pct * 0.35
                + acoustic_index * 1.4
                + (rpm_jitter_per_s / 100.0) * 3.5
        }
        "S2_CPU_Sustained" | "P07_Heavy_CPU_Build" => {
            // Sustained CPU: strongly penalize >86C & throttling, moderate acoustic weight
            (cpu_p95 - 85.0).max(0.0) * 4.5
                + (cpu_mean - 80.0).max(0.0) * 2.0
                + cpu_throttle_pct * 0.70
                + acoustic_index * 0.55
                + (rpm_jitter_per_s / 100.0) * 1.0
        }
        "S3_GPU_Sustained" | "P06_AAA_Gaming" | "P08_AI_GPU_Compute" => {
            // Sustained GPU: keep GPU <= 76C, avoid unnecessary CPU fan noise
            (gpu_p95 - 75.0).max(0.0) * 4.5
                + (gpu_mean - 71.0).max(0.0) * 2.0
                + (cpu_p95 - 85.0).max(0.0) * 1.5
                + acoustic_index * 0.75
                + (rpm_jitter_per_s / 100.0) * 1.0
        }
        "P05_Esports_Game" | "P09_Step_Load_Cooldown" => {
            // Balanced CPU+GPU / step-load cooldown: smooth transitions + good thermal/noise balance
            (cpu_p95 - 87.0).max(0.0) * 3.0
                + (gpu_p95 - 76.0).max(0.0) * 3.5
                + cpu_throttle_pct * 0.45
                + acoustic_index * 0.85
                + (rpm_jitter_per_s / 100.0) * 2.2
        }
        _ => {
            // S4_Dual_Combined / P10_Extreme_Dual_Burn: shared heatpipe thermal ceiling protection
            (cpu_p95 - 87.0).max(0.0) * 4.0
                + (gpu_p95 - 78.0).max(0.0) * 4.0
                + cpu_throttle_pct * 0.65
                + acoustic_index * 0.40
                + (rpm_jitter_per_s / 100.0) * 0.8
        }
    };

    ScenarioMetrics {
        scenario: scenario.to_string(),
        samples: rows.len(),
        cpu_mean,
        cpu_p95,
        cpu_max,
        cpu_std,
        cpu_throttle_pct,
        gpu_mean,
        gpu_p95,
        gpu_max,
        gpu_std,
        gpu_power_mean_w,
        cpu_rpm_mean,
        gpu_rpm_mean,
        acoustic_index,
        rpm_jitter_per_s,
        score,
    }
}

/// Closed-loop heuristic optimizer that diagnoses per-scenario thermal/acoustic bottlenecks
/// and emits the next round's decoupled parameters + human-readable rationale.
pub fn propose_next_params(
    next_round: usize,
    prev: &RoundEvaluation,
    best: &RoundEvaluation,
) -> (DualControllerParams, Vec<String>) {
    let mut notes = Vec::new();
    let mut base = if prev.total_score > best.total_score * 1.03 && !best.params.linked_baseline {
        notes.push(format!(
            "上轮综合评分 {:.2} 较历史最优 {:.2} 回退，回滚至 Round {} 参数并小步微调",
            prev.total_score, best.total_score, best.round
        ));
        best.params.clone()
    } else {
        prev.params.clone()
    };

    let scale = if next_round >= 3 { 0.65 } else { 1.0 };
    base.name = format!("R{}_AutoTuned_Iter{}", next_round, next_round.saturating_sub(1));
    base.linked_baseline = false;

    let find = |name: &str| prev.scenarios.iter().find(|s| s.scenario == name);

    // 1. Diagnose S1_CPU_Burst (sawtooth jitter & burst acoustics)
    if let Some(s1) = find("S1_CPU_Burst") {
        if s1.rpm_jitter_per_s > 180.0 || s1.acoustic_index > 18.0 {
            let dh = 0.6 * scale;
            base.cpu.burst_hold_s += dh;
            base.cpu.alpha_slow = (base.cpu.alpha_slow - 0.03 * scale).max(0.08);
            base.cpu.hyst_down_c += 0.6 * scale;
            notes.push(format!(
                "[S1 突刺] 转速抖动 {:.0} RPM/s、噪声指数 {:.1} 偏高 -> 延长 CPU burst_hold_s (+{:.2}s) 并收紧慢滤波 alpha_slow={:.2}",
                s1.rpm_jitter_per_s, s1.acoustic_index, dh, base.cpu.alpha_slow
            ));
        } else if s1.cpu_p95 > 92.0 && s1.acoustic_index < 12.0 {
            let dh = 0.35 * scale;
            base.cpu.burst_hold_s = (base.cpu.burst_hold_s - dh).max(0.8);
            base.cpu.points[1].pwm = base.cpu.points[1].pwm.saturating_add((4.0 * scale) as u8);
            notes.push(format!(
                "[S1 突刺] CPU P95={:.1}°C 偏高且仍有噪声余量 -> 适度抬高基础风量并缩短 burst_hold_s (-{:.2}s)",
                s1.cpu_p95, dh
            ));
        }
    }

    // 2. Diagnose S2_CPU_Sustained (sustained thermal headroom & cross-pipe assist)
    if let Some(s2) = find("S2_CPU_Sustained") {
        if s2.cpu_p95 > 86.0 || s2.cpu_throttle_pct > 15.0 {
            let dp = (7.0 * scale).round() as u8;
            let dt = (2.0 * scale).round() as u8;
            base.cpu.points[2].pwm = base.cpu.points[2].pwm.saturating_add(dp);
            base.cpu.points[3].pwm = base.cpu.points[3].pwm.saturating_add(dp);
            base.cpu.points[3].temp = base.cpu.points[3].temp.saturating_sub(dt);
            base.cpu.points[4].temp = base.cpu.points[4].temp.saturating_sub(dt);
            base.cpu.lead_kd += 0.25 * scale;
            base.cross_c2g_ratio += 0.14 * scale;
            base.cross_c2g_temp -= 2.0 * scale;
            notes.push(format!(
                "[S2 CPU持续] CPU P95={:.1}°C (≥90°C占比 {:.0}%) -> 上调 CPU 中高段 PWM (+{}%), 前移温控拐点, 增强共享热管跨通道协同 cross_c2g={:.2}",
                s2.cpu_p95, s2.cpu_throttle_pct, dp, base.cross_c2g_ratio
            ));
        } else if s2.cpu_p95 < 79.0 && s2.acoustic_index > 28.0 {
            let dp = (5.0 * scale).round() as u8;
            base.cpu.points[2].pwm = base.cpu.points[2].pwm.saturating_sub(dp);
            base.cpu.points[3].pwm = base.cpu.points[3].pwm.saturating_sub(dp);
            notes.push(format!(
                "[S2 CPU持续] CPU 温控余量充足 (P95={:.1}°C) 但噪声 {:.1} 偏高 -> 下调 CPU 中高段 PWM (-{}%)",
                s2.cpu_p95, s2.acoustic_index, dp
            ));
        }
    }

    // 3. Diagnose S3_GPU_Sustained (independent GPU channel tuning)
    if let Some(s3) = find("S3_GPU_Sustained") {
        if s3.gpu_p95 > 76.0 {
            let dp = (7.0 * scale).round() as u8;
            let dt = (2.0 * scale).round() as u8;
            base.gpu.points[2].pwm = base.gpu.points[2].pwm.saturating_add(dp);
            base.gpu.points[3].pwm = base.gpu.points[3].pwm.saturating_add(dp);
            base.gpu.points[3].temp = base.gpu.points[3].temp.saturating_sub(dt);
            base.cross_g2c_ratio += 0.10 * scale;
            notes.push(format!(
                "[S3 GPU持续] GPU P95={:.1}°C > 76°C -> 抬高 GPU 中高段 PWM (+{}%) 并适度增强 cross_g2c={:.2}",
                s3.gpu_p95, dp, base.cross_g2c_ratio
            ));
        } else if s3.gpu_p95 < 69.0 && s3.acoustic_index > 16.0 {
            let dp = (6.0 * scale).round() as u8;
            base.gpu.points[1].pwm = base.gpu.points[1].pwm.saturating_sub(dp);
            base.gpu.points[2].pwm = base.gpu.points[2].pwm.saturating_sub(dp);
            base.cross_g2c_ratio = (base.cross_g2c_ratio - 0.08 * scale).max(0.20);
            notes.push(format!(
                "[S3 GPU持续] GPU 温度余量充足 (P95={:.1}°C) -> 降低 GPU 中低段 PWM (-{}%) 以进一步静音",
                s3.gpu_p95, dp
            ));
        }
    }

    // 4. Diagnose S4_Dual_Combined (dual saturation check)
    if let Some(s4) = find("S4_Dual_Combined") {
        if s4.cpu_p95 > 89.0 && s4.gpu_p95 > 78.0 {
            base.cpu.step_up = base.cpu.step_up.saturating_add(2);
            base.gpu.step_up = base.gpu.step_up.saturating_add(2);
            base.cross_c2g_ratio += 0.08 * scale;
            base.cross_g2c_ratio += 0.08 * scale;
            notes.push(format!(
                "[S4 双烤] CPU P95={:.1}°C / GPU P95={:.1}°C 同时偏高 -> 提升爬坡速率 step_up 与双向协同系数",
                s4.cpu_p95, s4.gpu_p95
            ));
        }
    }

    if notes.is_empty() {
        // Fine exploration step
        base.cpu.burst_hold_s += 0.25;
        base.cpu.points[1].pwm = base.cpu.points[1].pwm.saturating_sub(3);
        notes.push("各场景均已处于目标区间，微调低负载静音度与突刺滤波窗口进行精修".into());
    }

    base.sanitize();
    (base, notes)
}

pub fn render_markdown_report(rounds: &[RoundEvaluation]) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# CPU/GPU 独立解耦风扇曲线自动调优实机验证报告\n");

    let baseline = rounds.first();
    let best = rounds
        .iter()
        .min_by(|a, b| a.total_score.total_cmp(&b.total_score));

    if let (Some(b0), Some(bm)) = (baseline, best) {
        let improve_pct = if b0.total_score > 1e-6 {
            (b0.total_score - bm.total_score) / b0.total_score * 100.0
        } else {
            0.0
        };
        let _ = writeln!(out, "## 1. 核心结论\n");
        let _ = writeln!(
            out,
            "- **基线方案 (Round 0 / 当前默认联动曲线)** 综合损失分: `{:.2}`",
            b0.total_score
        );
        let _ = writeln!(
            out,
            "- **最优解耦方案 (Round {} / {})** 综合损失分: `{:.2}` (较基线降低 **{:.1}%**)",
            bm.round, bm.name, bm.total_score, improve_pct
        );
        let _ = writeln!(out, "- 指标越低越优，综合考量 CPU/GPU P95 温度、≥90°C 过热占比、气动噪声指数 (RPM⁵) 与转速抖动 (|ΔRPM|/s)\n");
    }

    let _ = writeln!(out, "## 2. 轮次总览对比\n");
    let _ = writeln!(
        out,
        "| 轮次 | 策略名称 | S1 突刺 | S2 CPU持续 | S3 GPU持续 | S4 双烤 | 综合损失分 |"
    );
    let _ = writeln!(out, "| :--- | :--- | ---: | ---: | ---: | ---: | ---: |");
    for r in rounds {
        let s = |k: &str| {
            r.scenarios
                .iter()
                .find(|x| x.scenario == k)
                .map(|x| format!("{:.2}", x.score))
                .unwrap_or_else(|| "-".into())
        };
        let _ = writeln!(
            out,
            "| Round {} | {} | {} | {} | {} | {} | **{:.2}** |",
            r.round,
            r.name,
            s("S1_CPU_Burst"),
            s("S2_CPU_Sustained"),
            s("S3_GPU_Sustained"),
            s("S4_Dual_Combined"),
            r.total_score
        );
    }

    let _ = writeln!(out, "\n## 3. 分场景实测数据明细\n");
    for r in rounds {
        let _ = writeln!(out, "### Round {}: {}\n", r.round, r.name);
        if !r.adjustments.is_empty() {
            let _ = writeln!(out, "**本轮自动调优决策**:");
            for a in &r.adjustments {
                let _ = writeln!(out, "- {}", a);
            }
            let _ = writeln!(out);
        }
        let _ = writeln!(
            out,
            "| 场景 | CPU均值/P95/峰值 (°C) | CPU≥90°C | GPU均值/P95/峰值 (°C) | GPU功耗 (W) | CPU/GPU均值转速 (RPM) | 噪声指数 | 转速抖动 (RPM/s) | 评分 |"
        );
        let _ = writeln!(
            out,
            "| :--- | :---: | ---: | :---: | ---: | :---: | ---: | ---: | ---: |"
        );
        for sc in &r.scenarios {
            let _ = writeln!(
                out,
                "| {} | {:.1} / {:.1} / {} | {:.0}% | {:.1} / {:.1} / {} | {:.1} | {:.0} / {:.0} | {:.1} | {:.0} | {:.2} |",
                sc.scenario,
                sc.cpu_mean,
                sc.cpu_p95,
                sc.cpu_max,
                sc.cpu_throttle_pct,
                sc.gpu_mean,
                sc.gpu_p95,
                sc.gpu_max,
                sc.gpu_power_mean_w,
                sc.cpu_rpm_mean,
                sc.gpu_rpm_mean,
                sc.acoustic_index,
                sc.rpm_jitter_per_s,
                sc.score
            );
        }
        let _ = writeln!(out);
    }

    if let Some(bm) = best {
        let _ = writeln!(out, "## 4. 实机验证最优解耦曲线参数 (Round {})\n", bm.round);
        let fmt_pts = |pts: &[crate::controller::CurvePoint; 5]| {
            pts.iter()
                .map(|p| format!("{}°C→{}%", p.temp, p.pwm))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let _ = writeln!(out, "- **CPU 曲线**: {}", fmt_pts(&bm.params.cpu.points));
        let _ = writeln!(
            out,
            "- **CPU 滤波与控制**: `alpha_fast={:.2}`, `alpha_slow={:.2}`, `burst_hold_s={:.2}s`, `lead_kd={:.2}`, `hyst_down={:.1}°C`, `step=+{}/-{}`",
            bm.params.cpu.alpha_fast,
            bm.params.cpu.alpha_slow,
            bm.params.cpu.burst_hold_s,
            bm.params.cpu.lead_kd,
            bm.params.cpu.hyst_down_c,
            bm.params.cpu.step_up,
            bm.params.cpu.step_down
        );
        let _ = writeln!(out, "- **GPU 曲线**: {}", fmt_pts(&bm.params.gpu.points));
        let _ = writeln!(
            out,
            "- **GPU 滤波与控制**: `alpha_fast={:.2}`, `alpha_slow={:.2}`, `burst_hold_s={:.2}s`, `lead_kd={:.2}`, `hyst_down={:.1}°C`, `step=+{}/-{}`",
            bm.params.gpu.alpha_fast,
            bm.params.gpu.alpha_slow,
            bm.params.gpu.burst_hold_s,
            bm.params.gpu.lead_kd,
            bm.params.gpu.hyst_down_c,
            bm.params.gpu.step_up,
            bm.params.gpu.step_down
        );
        let _ = writeln!(
            out,
            "- **共享热管跨通道协同**: `CPU≥{:.0}°C → GPU≥{:.0}%×CPU_PWM`, `GPU≥{:.0}°C → CPU≥{:.0}%×GPU_PWM`",
            bm.params.cross_c2g_temp,
            bm.params.cross_c2g_ratio * 100.0,
            bm.params.cross_g2c_temp,
            bm.params.cross_g2c_ratio * 100.0
        );
    }

    out
}
