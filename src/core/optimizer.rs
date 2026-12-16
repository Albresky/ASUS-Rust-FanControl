use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::core::curve::CurvePoint;

/// User preference for heuristic multi-objective fan curve search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OptimizationGoal {
    Silent,
    Balanced,
    Cool,
}

impl Default for OptimizationGoal {
    fn default() -> Self {
        Self::Balanced
    }
}

/// Phase 1: Measured hardware fan characteristics from active PWM sweep.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FanHardwareProfile {
    pub calibrated: bool,
    pub cpu_spinup_pwm: u8,
    pub gpu_spinup_pwm: u8,
    pub cpu_max_rpm: u32,
    pub gpu_max_rpm: u32,
    /// PWM% where marginal RPM/PWM efficiency starts dropping sharply (acoustic sweet-spot cap).
    pub efficiency_knee_pwm: u8,
    /// Measured (pwm_pct, cpu_rpm, gpu_rpm) sweep samples.
    pub sweep_points: Vec<(u8, u32, u32)>,
}

impl Default for FanHardwareProfile {
    fn default() -> Self {
        Self {
            calibrated: false,
            cpu_spinup_pwm: 25,
            gpu_spinup_pwm: 25,
            cpu_max_rpm: 5800,
            gpu_max_rpm: 5600,
            efficiency_knee_pwm: 88,
            sweep_points: Vec::new(),
        }
    }
}

impl FanHardwareProfile {
    /// Extracts spin-up deadband, max RPM, and acoustic efficiency knee from sweep samples.
    pub fn from_sweep(mut samples: Vec<(u8, u32, u32)>) -> Self {
        samples.sort_by_key(|s| s.0);
        if samples.is_empty() {
            return Self::default();
        }

        let cpu_spin = samples
            .iter()
            .find(|(_, c, _)| *c >= 400)
            .map(|(p, _, _)| (*p).clamp(15, 45))
            .unwrap_or(25);
        let gpu_spin = samples
            .iter()
            .find(|(_, _, g)| *g >= 400)
            .map(|(p, _, _)| (*p).clamp(15, 45))
            .unwrap_or(25);

        let cpu_max = samples.iter().map(|(_, c, _)| *c).max().unwrap_or(5800).max(2000);
        let gpu_max = samples.iter().map(|(_, _, g)| *g).max().unwrap_or(5600).max(2000);

        // Estimate mid-range slope (35%..75%) and find knee where marginal dRPM/dPWM drops < 45% of mid slope
        let mut mid_slopes = Vec::new();
        for w in samples.windows(2) {
            let dp = (w[1].0 as f64 - w[0].0 as f64).max(1.0);
            let avg_rpm0 = (w[0].1 + w[0].2) as f64 * 0.5;
            let avg_rpm1 = (w[1].1 + w[1].2) as f64 * 0.5;
            if w[0].0 >= 30 && w[1].0 <= 80 {
                mid_slopes.push((avg_rpm1 - avg_rpm0) / dp);
            }
        }
        let ref_slope = if mid_slopes.is_empty() {
            50.0
        } else {
            (mid_slopes.iter().sum::<f64>() / mid_slopes.len() as f64).max(15.0)
        };

        let mut knee = 88u8;
        for w in samples.windows(2) {
            if w[0].0 >= 65 {
                let dp = (w[1].0 as f64 - w[0].0 as f64).max(1.0);
                let avg_rpm0 = (w[0].1 + w[0].2) as f64 * 0.5;
                let avg_rpm1 = (w[1].1 + w[1].2) as f64 * 0.5;
                let slope = (avg_rpm1 - avg_rpm0) / dp;
                if slope < ref_slope * 0.45 {
                    knee = w[0].0.clamp(75, 95);
                    break;
                }
            }
        }

        Self {
            calibrated: true,
            cpu_spinup_pwm: cpu_spin,
            gpu_spinup_pwm: gpu_spin,
            cpu_max_rpm: cpu_max,
            gpu_max_rpm: gpu_max,
            efficiency_knee_pwm: knee,
            sweep_points: samples,
        }
    }

    /// Interpolates expected normalized RPM (0.0..1.0) at a given PWM%.
    pub fn normalized_rpm(&self, pwm: f64, for_gpu: bool) -> f64 {
        let p = pwm.clamp(0.0, 100.0);
        if self.sweep_points.len() >= 2 {
            let max_r = if for_gpu {
                self.gpu_max_rpm.max(1000) as f64
            } else {
                self.cpu_max_rpm.max(1000) as f64
            };
            for w in self.sweep_points.windows(2) {
                let p0 = w[0].0 as f64;
                let p1 = w[1].0 as f64;
                if p >= p0 && p <= p1 {
                    let r0 = if for_gpu { w[0].2 } else { w[0].1 } as f64;
                    let r1 = if for_gpu { w[1].2 } else { w[1].1 } as f64;
                    let frac = (p - p0) / (p1 - p0).max(1.0);
                    return ((r0 + frac * (r1 - r0)) / max_r).clamp(0.0, 1.0);
                }
            }
        }
        // Fallback linear model above spinup
        let spin = if for_gpu {
            self.gpu_spinup_pwm as f64
        } else {
            self.cpu_spinup_pwm as f64
        };
        if p < spin * 0.8 {
            0.0
        } else {
            ((p - spin * 0.5) / (100.0 - spin * 0.5)).clamp(0.0, 1.0)
        }
    }
}

/// Phase 2: Passive online thermal learning profile accumulated during real daily usage.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ThermalLearningProfile {
    pub total_samples: u64,
    pub idle_cpu_ema: f64,
    pub idle_gpu_ema: f64,
    pub high_load_cpu_ema: f64,
    pub high_load_gpu_ema: f64,
    pub throttle_events_cpu: u32,
    pub throttle_events_gpu: u32,
    /// Temperature histogram in 5°C buckets from 35°C..100°C (13 buckets)
    pub cpu_temp_hist: [u32; 13],
    pub gpu_temp_hist: [u32; 13],
    /// Average observed GPU power (W) under load
    pub avg_load_gpu_power_w: f64,
    pub load_power_samples: u32,
}

impl Default for ThermalLearningProfile {
    fn default() -> Self {
        Self {
            total_samples: 0,
            idle_cpu_ema: 46.0,
            idle_gpu_ema: 42.0,
            high_load_cpu_ema: 78.0,
            high_load_gpu_ema: 72.0,
            throttle_events_cpu: 0,
            throttle_events_gpu: 0,
            cpu_temp_hist: [0; 13],
            gpu_temp_hist: [0; 13],
            avg_load_gpu_power_w: 0.0,
            load_power_samples: 0,
        }
    }
}

impl ThermalLearningProfile {
    pub fn observe(
        &mut self,
        cpu_temp: Option<u8>,
        gpu_temp: Option<u8>,
        cpu_load_pct: Option<f32>,
        gpu_power_w: Option<f32>,
    ) {
        if cpu_temp.is_none() && gpu_temp.is_none() {
            return;
        }
        self.total_samples = self.total_samples.saturating_add(1);
        let alpha_slow = 0.04;

        if let Some(ct) = cpu_temp {
            let bucket = (((ct as i32 - 35) / 5).clamp(0, 12)) as usize;
            self.cpu_temp_hist[bucket] = self.cpu_temp_hist[bucket].saturating_add(1);
            if ct >= 90 {
                self.throttle_events_cpu = self.throttle_events_cpu.saturating_add(1);
            }
            let c = ct as f64;
            let is_idle = cpu_load_pct.is_some_and(|u| u < 15.0) || ct <= 52;
            let is_heavy = cpu_load_pct.is_some_and(|u| u > 55.0) || ct >= 72;
            if is_idle {
                if self.total_samples <= 5 {
                    self.idle_cpu_ema = c;
                } else {
                    self.idle_cpu_ema += (c - self.idle_cpu_ema) * alpha_slow;
                }
            }
            if is_heavy {
                self.high_load_cpu_ema += (c - self.high_load_cpu_ema) * alpha_slow;
            }
        }

        if let Some(gt) = gpu_temp {
            let bucket = (((gt as i32 - 35) / 5).clamp(0, 12)) as usize;
            self.gpu_temp_hist[bucket] = self.gpu_temp_hist[bucket].saturating_add(1);
            if gt >= 86 {
                self.throttle_events_gpu = self.throttle_events_gpu.saturating_add(1);
            }
            let g = gt as f64;
            let is_idle = gpu_power_w.is_some_and(|w| w < 18.0) || gt <= 48;
            let is_heavy = gpu_power_w.is_some_and(|w| w > 45.0) || gt >= 66;
            if is_idle {
                if self.total_samples <= 5 {
                    self.idle_gpu_ema = g;
                } else {
                    self.idle_gpu_ema += (g - self.idle_gpu_ema) * alpha_slow;
                }
            }
            if is_heavy {
                self.high_load_gpu_ema += (g - self.high_load_gpu_ema) * alpha_slow;
            }
        }

        if let Some(pw) = gpu_power_w {
            if pw > 25.0 {
                self.load_power_samples = self.load_power_samples.saturating_add(1);
                let n = self.load_power_samples.min(50) as f64;
                self.avg_load_gpu_power_w += (pw as f64 - self.avg_load_gpu_power_w) / n;
            }
        }
    }

    /// Computes approximate 90th-percentile temperature from histogram.
    pub fn p90_temp(&self, for_gpu: bool) -> Option<u8> {
        let hist = if for_gpu {
            &self.gpu_temp_hist
        } else {
            &self.cpu_temp_hist
        };
        let total: u32 = hist.iter().sum();
        if total < 10 {
            return None;
        }
        let target = (total as f64 * 0.90).ceil() as u32;
        let mut acc = 0u32;
        for (i, &cnt) in hist.iter().enumerate() {
            acc += cnt;
            if acc >= target {
                return Some((37 + i * 5) as u8);
            }
        }
        Some(95)
    }
}

/// Combined persisted smart optimizer state (`C:\ProgramData\TufFanControl\smart_profile.toml`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SmartProfile {
    pub hardware: FanHardwareProfile,
    pub thermal: ThermalLearningProfile,
}

impl SmartProfile {
    pub fn default_path() -> PathBuf {
        let base = std::env::var_os("ProgramData")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
        base.join("TufFanControl").join("smart_profile.toml")
    }

    pub fn load_or_default(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(s) => toml::from_str(&s).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(path, text).map_err(|e| e.to_string())
    }
}

#[derive(Debug, Clone)]
pub struct OptimizationResult {
    pub points: Vec<CurvePoint>,
    /// 0..100 acoustic quietness score (higher = quieter)
    pub quiet_score: u8,
    /// 0..100 thermal headroom score (higher = cooler)
    pub cooling_score: u8,
}

/// Heuristic multi-objective fan curve search (Simulated Annealing + Coordinate Refinement)
/// driven by Phase 1 hardware calibration and Phase 2 online thermal learning.
pub fn search_optimal_curve(
    profile: &SmartProfile,
    goal: OptimizationGoal,
    min_pwm_clamp: u8,
    max_pwm_clamp: u8,
    for_gpu: bool,
) -> OptimizationResult {
    let spin_floor = if for_gpu {
        profile.hardware.gpu_spinup_pwm
    } else {
        profile.hardware.cpu_spinup_pwm
    }
    .max(min_pwm_clamp)
    .clamp(15, 48);

    let max_p = max_pwm_clamp.max(spin_floor + 20).min(100);
    let knee = profile.hardware.efficiency_knee_pwm.clamp(72, max_p);

    // Ambient / baseline thermal floor learned from Phase 2 (clamped to realistic 36..58°C)
    let idle_floor = if profile.thermal.total_samples >= 20 {
        let raw = if for_gpu {
            profile.thermal.idle_gpu_ema
        } else {
            profile.thermal.idle_cpu_ema
        };
        raw.clamp(36.0, 58.0)
    } else if for_gpu {
        42.0
    } else {
        46.0
    };

    // Throttle pressure factor from Phase 2 observed >=90°C events
    let throttle_cnt = if for_gpu {
        profile.thermal.throttle_events_gpu
    } else {
        profile.thermal.throttle_events_cpu
    };
    let throttle_ratio = if profile.thermal.total_samples >= 20 {
        (throttle_cnt as f64 / profile.thermal.total_samples as f64).clamp(0.0, 0.25)
    } else {
        0.0
    };

    // Goal-specific weights and target temperatures
    let (w_noise, w_temp, target_hi_t, target_mid_pwm_bias) = match goal {
        OptimizationGoal::Silent => (2.4, 1.0, 84.0, -8.0),
        OptimizationGoal::Balanced => (1.3, 1.5, 77.0, 0.0),
        OptimizationGoal::Cool => (0.65, 2.5, 70.0, 10.0),
    };

    // Build initial anchor temperatures anchored to learned idle floor
    let t0 = (idle_floor + 2.0).round().clamp(38.0, 55.0) as u8;
    let t4 = match goal {
        OptimizationGoal::Silent => (93.0 - throttle_ratio * 24.0).round().clamp(86.0, 94.0) as u8,
        OptimizationGoal::Balanced => (89.0 - throttle_ratio * 20.0).round().clamp(83.0, 91.0) as u8,
        OptimizationGoal::Cool => (84.0 - throttle_ratio * 16.0).round().clamp(78.0, 86.0) as u8,
    };
    let span = (t4 - t0).max(28) as f64;
    let temps = [
        t0,
        (t0 as f64 + span * 0.28).round() as u8,
        (t0 as f64 + span * 0.56).round() as u8,
        (t0 as f64 + span * 0.80).round() as u8,
        t4,
    ];

    // Initial candidate PWM vector
    let mut best_pwms = [
        spin_floor,
        ((spin_floor as f64 + 14.0 + target_mid_pwm_bias * 0.5).round() as u8).clamp(spin_floor, max_p),
        ((spin_floor as f64 + 34.0 + target_mid_pwm_bias).round() as u8).clamp(spin_floor, max_p),
        ((knee as f64 - 4.0 + target_mid_pwm_bias * 0.5).round() as u8).clamp(spin_floor, max_p),
        max_p,
    ];
    enforce_constraints(&temps, &mut best_pwms, spin_floor, max_p);

    // Objective evaluation using calibrated aeroacoustic 5th-power law + thermal surrogate
    let evaluate = |pwms: &[u8; 5]| -> f64 {
        let mut cost = 0.0;
        // Workload temperature probes weighted by real Phase 2 histogram if available
        let probes = [
            (temps[0] as f64, 0.12),
            (temps[1] as f64, 0.24),
            (temps[2] as f64, 0.30),
            (temps[3] as f64, 0.22),
            (temps[4] as f64, 0.12),
        ];

        for (idx, &(t_probe, base_w)) in probes.iter().enumerate() {
            let p = pwms[idx] as f64;
            let norm_rpm = profile.hardware.normalized_rpm(p, for_gpu);

            // Aeroacoustic noise penalty ~ RPM^5 + extra penalty past efficiency knee
            let knee_excess = ((p - knee as f64).max(0.0) / 15.0).powi(2) * 0.35;
            let noise_cost = norm_rpm.powi(5) + knee_excess;

            // Thermal cooling adequacy: expected heat dissipation vs probe thermal demand
            let demand = ((t_probe - idle_floor) / (target_hi_t - idle_floor).max(15.0)).clamp(0.0, 1.35);
            let boost = 1.0 + throttle_ratio * 1.8;
            let deficit = (demand * boost - norm_rpm).max(0.0);
            let thermal_cost = deficit.powi(2) * 2.6;

            cost += base_w * (w_noise * noise_cost + w_temp * thermal_cost);
        }

        // Smoothness penalty (discourages jagged slope jumps between adjacent segments)
        let mut prev_slope: Option<f64> = None;
        for i in 0..4 {
            let dt = (temps[i + 1] - temps[i]).max(1) as f64;
            let slope = (pwms[i + 1] as f64 - pwms[i] as f64) / dt;
            if let Some(ps) = prev_slope {
                cost += 0.08 * (slope - ps).powi(2);
            }
            prev_slope = Some(slope);
        }
        cost
    };

    let mut best_cost = evaluate(&best_pwms);
    let mut cur_pwms = best_pwms;
    let mut cur_cost = best_cost;

    // Deterministic Xorshift64 PRNG for repeatable Simulated Annealing
    let mut rng: u64 = 0x5455_4646_414E_0200 ^ (profile.thermal.total_samples.wrapping_mul(31));
    let mut next_u64 = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };

    let iters = 600usize;
    for step in 0..iters {
        let temp_sa = 0.25 * (1.0 - step as f64 / iters as f64).powi(2) + 0.002;
        let mut cand = cur_pwms;
        // Mutate one interior or low-end node (keep top node pinned near max_p for safety)
        let idx = (next_u64() % 4) as usize;
        let delta = ((next_u64() % 11) as i32) - 5; // -5..+5%
        cand[idx] = (cand[idx] as i32 + delta).clamp(spin_floor as i32, max_p as i32) as u8;
        enforce_constraints(&temps, &mut cand, spin_floor, max_p);

        let c_cost = evaluate(&cand);
        let diff = c_cost - cur_cost;
        let accept = diff < 0.0 || {
            let u = (next_u64() as f64) / (u64::MAX as f64);
            u < (-diff / temp_sa).exp()
        };
        if accept {
            cur_pwms = cand;
            cur_cost = c_cost;
            if cur_cost < best_cost {
                best_cost = cur_cost;
                best_pwms = cur_pwms;
            }
        }
    }

    // Final deterministic coordinate polish (±1%)
    for _ in 0..3 {
        for idx in 0..4 {
            for delta in [-1i32, 1i32] {
                let mut cand = best_pwms;
                cand[idx] = (cand[idx] as i32 + delta).clamp(spin_floor as i32, max_p as i32) as u8;
                enforce_constraints(&temps, &mut cand, spin_floor, max_p);
                let c_cost = evaluate(&cand);
                if c_cost < best_cost {
                    best_cost = c_cost;
                    best_pwms = cand;
                }
            }
        }
    }

    // Compute intuitive 0..100 quietness & cooling scores
    let avg_mid_rpm = (profile.hardware.normalized_rpm(best_pwms[1] as f64, for_gpu)
        + profile.hardware.normalized_rpm(best_pwms[2] as f64, for_gpu))
        * 0.5;
    let quiet_score = ((1.0 - avg_mid_rpm.powf(1.4)) * 100.0).round().clamp(15.0, 99.0) as u8;
    let avg_hi_rpm = (profile.hardware.normalized_rpm(best_pwms[2] as f64, for_gpu)
        + profile.hardware.normalized_rpm(best_pwms[3] as f64, for_gpu))
        * 0.5;
    let cooling_score = (avg_hi_rpm * 100.0).round().clamp(25.0, 99.0) as u8;

    let points = (0..5)
        .map(|i| CurvePoint::new(temps[i], best_pwms[i]))
        .collect();

    OptimizationResult {
        points,
        quiet_score,
        cooling_score,
    }
}

fn enforce_constraints(temps: &[u8; 5], pwms: &mut [u8; 5], min_p: u8, max_p: u8) {
    pwms[0] = pwms[0].clamp(min_p, max_p);
    for i in 1..5 {
        let dt = (temps[i] - temps[i - 1]).max(1) as f64;
        let max_inc = (dt * 3.5).round() as u8;
        let lo = pwms[i - 1];
        let hi = lo.saturating_add(max_inc).min(max_p);
        pwms[i] = pwms[i].clamp(lo, hi);
    }
    // High-temp safety ceiling
    pwms[4] = pwms[4].max(max_p.saturating_sub(5)).min(max_p);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_profile_detects_spinup_and_knee() {
        let samples = vec![
            (0, 0, 0),
            (15, 0, 0),
            (25, 1400, 1300),
            (40, 2400, 2200),
            (60, 3800, 3600),
            (80, 5200, 5000),
            (90, 5500, 5300),
            (100, 5600, 5400),
        ];
        let hw = FanHardwareProfile::from_sweep(samples);
        assert!(hw.calibrated);
        assert_eq!(hw.cpu_spinup_pwm, 25);
        assert_eq!(hw.cpu_max_rpm, 5600);
        assert!(hw.efficiency_knee_pwm >= 75 && hw.efficiency_knee_pwm <= 90);
    }

    #[test]
    fn heuristic_search_respects_monotonicity_and_goals() {
        let profile = SmartProfile::default();
        let silent = search_optimal_curve(&profile, OptimizationGoal::Silent, 20, 100, false);
        let cool = search_optimal_curve(&profile, OptimizationGoal::Cool, 20, 100, false);

        assert_eq!(silent.points.len(), 5);
        assert_eq!(cool.points.len(), 5);
        for w in silent.points.windows(2) {
            assert!(w[1].temp > w[0].temp);
            assert!(w[1].pwm >= w[0].pwm);
        }
        // Cool preference must yield higher mid-range fan duty than Silent
        assert!(cool.points[2].pwm >= silent.points[2].pwm);
    }
}
