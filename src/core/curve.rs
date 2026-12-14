use serde::{Deserialize, Serialize};

use crate::config::{CurveConfig, SafetyConfig};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CurvePoint {
    pub temp: u8,
    pub pwm: u8,
}

impl CurvePoint {
    pub const fn new(temp: u8, pwm: u8) -> Self {
        Self { temp, pwm }
    }

    pub fn preset_quiet() -> Vec<Self> {
        vec![
            Self::new(45, 25),
            Self::new(60, 38),
            Self::new(72, 55),
            Self::new(82, 75),
            Self::new(92, 95),
        ]
    }

    pub fn preset_balanced() -> Vec<Self> {
        vec![
            Self::new(45, 30),
            Self::new(60, 48),
            Self::new(72, 68),
            Self::new(82, 85),
            Self::new(90, 100),
        ]
    }

    pub fn preset_aggressive() -> Vec<Self> {
        vec![
            Self::new(40, 40),
            Self::new(55, 60),
            Self::new(68, 80),
            Self::new(78, 92),
            Self::new(85, 100),
        ]
    }
}

/// Piecewise-linear fan curve controller with:
/// 1. Configurable rolling average smoothing
/// 2. Configurable downward hysteresis deadband
/// 3. Asymmetric slew-rate limiting (ramp up vs ramp down)
/// 4. EC write deadband to reduce unnecessary bus traffic
/// 5. Emergency thermal fail-safe override to 100% PWM
pub struct FanCurveEngine {
    cfg: CurveConfig,
    safety: SafetyConfig,
    temp_buf: Vec<f64>,
    temp_head: usize,
    temp_count: usize,
    effective_temp: Option<f64>,
    current_pwm: Option<f64>,
    last_written_pwm: Option<i32>,
    pub last_smoothed_temp: Option<f64>,
    pub last_target_pwm: Option<u8>,
    pub failsafe_triggered: bool,
}

impl FanCurveEngine {
    pub fn new(cfg: CurveConfig, safety: SafetyConfig) -> Self {
        let win = cfg.smooth_window.clamp(1, 20);
        Self {
            cfg,
            safety,
            temp_buf: vec![0.0; win],
            temp_head: 0,
            temp_count: 0,
            effective_temp: None,
            current_pwm: None,
            last_written_pwm: None,
            last_smoothed_temp: None,
            last_target_pwm: None,
            failsafe_triggered: false,
        }
    }

    pub fn update_config(&mut self, cfg: CurveConfig, safety: SafetyConfig) {
        let win = cfg.smooth_window.clamp(1, 20);
        if self.temp_buf.len() != win {
            self.temp_buf = vec![0.0; win];
            self.temp_head = 0;
            self.temp_count = 0;
        }
        self.cfg = cfg;
        self.safety = safety;
        // Force re-evaluation on next tick
        self.last_written_pwm = None;
    }

    pub fn reset_state(&mut self) {
        self.temp_head = 0;
        self.temp_count = 0;
        self.effective_temp = None;
        self.current_pwm = None;
        self.last_written_pwm = None;
        self.last_smoothed_temp = None;
        self.last_target_pwm = None;
        self.failsafe_triggered = false;
    }

    pub fn evaluate_piecewise(pts: &[CurvePoint], temp: f64) -> f64 {
        if pts.is_empty() {
            return 50.0;
        }
        if temp <= pts[0].temp as f64 {
            return pts[0].pwm as f64;
        }
        let last = pts.len() - 1;
        if temp >= pts[last].temp as f64 {
            return pts[last].pwm as f64;
        }
        for i in 0..last {
            let t0 = pts[i].temp as f64;
            let t1 = pts[i + 1].temp as f64;
            if temp >= t0 && temp <= t1 {
                let dt = t1 - t0;
                if dt <= 0.0 {
                    return pts[i + 1].pwm as f64;
                }
                let frac = (temp - t0) / dt;
                return pts[i].pwm as f64 + frac * (pts[i + 1].pwm as f64 - pts[i].pwm as f64);
            }
        }
        pts[last].pwm as f64
    }

    /// Feeds latest raw temperature and returns Some(pwm_pct) if EC should be written.
    pub fn step(&mut self, raw_temp: f64, force_write: bool) -> Option<u8> {
        // 0. Emergency fail-safe check (immediate 100% bypass)
        if self.safety.failsafe_enabled && raw_temp >= self.safety.failsafe_temp_c as f64 {
            self.failsafe_triggered = true;
            self.last_smoothed_temp = Some(raw_temp);
            self.last_target_pwm = Some(100);
            self.current_pwm = Some(100.0);
            if force_write || self.last_written_pwm != Some(100) {
                self.last_written_pwm = Some(100);
                return Some(100);
            }
            return None;
        }
        self.failsafe_triggered = false;

        // 1. Rolling average smoothing
        let win = self.temp_buf.len().max(1);
        self.temp_buf[self.temp_head] = raw_temp;
        self.temp_head = (self.temp_head + 1) % win;
        if self.temp_count < win {
            self.temp_count += 1;
        }
        let sum: f64 = self.temp_buf[..self.temp_count].iter().sum();
        let smooth = sum / self.temp_count as f64;
        self.last_smoothed_temp = Some(smooth);

        // 2. Downward hysteresis (bypassed at endpoints)
        let pts = &self.cfg.points;
        let min_t = pts.first().map(|p| p.temp as f64).unwrap_or(30.0);
        let max_t = pts.last().map(|p| p.temp as f64).unwrap_or(100.0);

        let eff = match self.effective_temp {
            None => smooth,
            Some(_) if smooth >= max_t || smooth <= min_t => smooth,
            Some(prev) if smooth > prev => smooth,
            Some(prev) if smooth <= prev - self.cfg.hysteresis_down_c => smooth,
            Some(prev) => prev,
        };
        self.effective_temp = Some(eff);

        // 3. Piecewise linear target
        let target = Self::evaluate_piecewise(pts, eff);

        // 4. Asymmetric slew-rate limiting
        let next_pwm = match self.current_pwm {
            None => target,
            Some(cur) if target > cur => (cur + self.cfg.max_step_up_pct).min(target),
            Some(cur) if target < cur => (cur - self.cfg.max_step_down_pct).max(target),
            Some(cur) => cur,
        };
        self.current_pwm = Some(next_pwm);

        let min_p = self.cfg.min_pwm_pct as i32;
        let max_p = self.cfg.max_pwm_pct as i32;
        let rounded = (next_pwm.round() as i32).clamp(min_p, max_p);
        self.last_target_pwm = Some(rounded as u8);

        // 5. EC write deadband
        let deadband = self.cfg.write_deadband_pct.max(1);
        let should_write = match self.last_written_pwm {
            None => true,
            Some(last) => {
                force_write
                    || (rounded - last).abs() >= deadband
                    || ((rounded == max_p || rounded == min_p) && rounded != last)
            }
        };

        if should_write && (force_write || self.last_written_pwm != Some(rounded)) {
            self.last_written_pwm = Some(rounded);
            Some(rounded as u8)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn piecewise_interpolation_works() {
        let pts = vec![CurvePoint::new(40, 20), CurvePoint::new(80, 100)];
        assert_eq!(FanCurveEngine::evaluate_piecewise(&pts, 30.0), 20.0);
        assert_eq!(FanCurveEngine::evaluate_piecewise(&pts, 60.0), 60.0);
        assert_eq!(FanCurveEngine::evaluate_piecewise(&pts, 95.0), 100.0);
    }

    #[test]
    fn hysteresis_prevents_small_drop() {
        let mut cfg = CurveConfig::default();
        cfg.smooth_window = 1;
        cfg.hysteresis_down_c = 4.0;
        cfg.max_step_up_pct = 100.0;
        cfg.max_step_down_pct = 100.0;
        cfg.write_deadband_pct = 1;

        let mut engine = FanCurveEngine::new(cfg, SafetyConfig::default());
        let p1 = engine.step(75.0, true).unwrap();
        // Drop by 2°C (< 4°C hysteresis) -> should hold PWM
        let p2 = engine.step(73.0, false);
        assert_eq!(p2, None);
        assert_eq!(engine.last_target_pwm, Some(p1));
        // Drop by 5°C (>= 4°C hysteresis) -> should decrease PWM
        let p3 = engine.step(70.0, false).unwrap();
        assert!(p3 < p1);
    }

    #[test]
    fn failsafe_forces_100_percent() {
        let mut engine = FanCurveEngine::new(CurveConfig::default(), SafetyConfig::default());
        let pwm = engine.step(97.0, false);
        assert_eq!(pwm, Some(100));
        assert!(engine.failsafe_triggered);
    }
}
