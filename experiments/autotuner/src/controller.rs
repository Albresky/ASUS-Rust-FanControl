use std::collections::VecDeque;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CurvePoint {
    pub temp: u8,
    pub pwm: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelParams {
    pub points: [CurvePoint; 5],
    /// Fast EMA smoothing factor (tracks real sustained ramps quickly)
    pub alpha_fast: f64,
    /// Slow EMA smoothing factor (absorbs short 1-3s PL2 micro-spikes)
    pub alpha_slow: f64,
    /// Seconds that T_fast must stay elevated above T_slow before ramping up to T_fast
    pub burst_hold_s: f64,
    /// Derivative anticipation gain on positive dT/dt (degC * s -> extra effective degC)
    pub lead_kd: f64,
    /// Downward hysteresis band in degC (prevents fan hunting during cooldown)
    pub hyst_down_c: f64,
    /// Max PWM rise per 0.5s tick (%)
    pub step_up: u8,
    /// Max PWM drop per 0.5s tick (%)
    pub step_down: u8,
    /// Minimum PWM delta to apply (%)
    pub deadband: u8,
    /// Hard fail-safe temperature (degC -> 100% PWM)
    pub fail_safe_c: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DualControllerParams {
    pub name: String,
    /// If true, emulates current v0.2.1 linked balanced curve (baseline)
    pub linked_baseline: bool,
    pub cpu: ChannelParams,
    pub gpu: ChannelParams,
    /// Shared heatpipe assist: when CPU eff >= cross_c2g_temp, GPU PWM >= cross_c2g * CPU PWM
    pub cross_c2g_temp: f64,
    pub cross_c2g_ratio: f64,
    /// Shared heatpipe assist: when GPU eff >= cross_g2c_temp, CPU PWM >= cross_g2c * GPU PWM
    pub cross_g2c_temp: f64,
    pub cross_g2c_ratio: f64,
}

impl DualControllerParams {
    /// Round 0: Emulates the current v0.2.1 default linked balanced strategy
    pub fn baseline_v021() -> Self {
        let pts = [
            CurvePoint { temp: 40, pwm: 0 },
            CurvePoint { temp: 55, pwm: 30 },
            CurvePoint { temp: 70, pwm: 55 },
            CurvePoint { temp: 82, pwm: 80 },
            CurvePoint { temp: 92, pwm: 100 },
        ];
        let ch = ChannelParams {
            points: pts,
            alpha_fast: 1.0,
            alpha_slow: 1.0,
            burst_hold_s: 0.0,
            lead_kd: 0.0,
            hyst_down_c: 3.0,
            step_up: 8,
            step_down: 3,
            deadband: 2,
            fail_safe_c: 96,
        };
        Self {
            name: "R0_Baseline_Linked_v021".into(),
            linked_baseline: true,
            cpu: ch.clone(),
            gpu: ch,
            cross_c2g_temp: 120.0,
            cross_c2g_ratio: 0.0,
            cross_g2c_temp: 120.0,
            cross_g2c_ratio: 0.0,
        }
    }

    /// Round 1: Initial decoupled CPU/GPU dual-time-constant + cross-assist candidate
    pub fn decoupled_initial() -> Self {
        Self {
            name: "R1_Decoupled_Init".into(),
            linked_baseline: false,
            cpu: ChannelParams {
                points: [
                    CurvePoint { temp: 45, pwm: 25 },
                    CurvePoint { temp: 62, pwm: 42 },
                    CurvePoint { temp: 74, pwm: 62 },
                    CurvePoint { temp: 84, pwm: 84 },
                    CurvePoint { temp: 91, pwm: 100 },
                ],
                alpha_fast: 0.55,
                alpha_slow: 0.14,
                burst_hold_s: 1.8,
                lead_kd: 0.55,
                hyst_down_c: 4.0,
                step_up: 10,
                step_down: 3,
                deadband: 2,
                fail_safe_c: 95,
            },
            gpu: ChannelParams {
                points: [
                    CurvePoint { temp: 45, pwm: 20 },
                    CurvePoint { temp: 58, pwm: 38 },
                    CurvePoint { temp: 68, pwm: 60 },
                    CurvePoint { temp: 76, pwm: 82 },
                    CurvePoint { temp: 83, pwm: 100 },
                ],
                alpha_fast: 0.45,
                alpha_slow: 0.22,
                burst_hold_s: 0.6,
                lead_kd: 0.35,
                hyst_down_c: 3.5,
                step_up: 9,
                step_down: 3,
                deadband: 2,
                fail_safe_c: 88,
            },
            cross_c2g_temp: 80.0,
            cross_c2g_ratio: 0.55,
            cross_g2c_temp: 73.0,
            cross_g2c_ratio: 0.45,
        }
    }

    pub fn sanitize(&mut self) {
        for ch in [&mut self.cpu, &mut self.gpu] {
            for i in 0..5 {
                ch.points[i].temp = ch.points[i].temp.clamp(35, 98);
                ch.points[i].pwm = ch.points[i].pwm.clamp(0, 100);
                if i > 0 {
                    if ch.points[i].temp <= ch.points[i - 1].temp + 3 {
                        ch.points[i].temp = (ch.points[i - 1].temp + 4).min(98);
                    }
                    if ch.points[i].pwm < ch.points[i - 1].pwm {
                        ch.points[i].pwm = ch.points[i - 1].pwm;
                    }
                }
            }
            ch.alpha_fast = ch.alpha_fast.clamp(0.25, 0.85);
            ch.alpha_slow = ch.alpha_slow.clamp(0.06, 0.40);
            ch.burst_hold_s = ch.burst_hold_s.clamp(0.0, 4.0);
            ch.lead_kd = ch.lead_kd.clamp(0.0, 1.8);
            ch.hyst_down_c = ch.hyst_down_c.clamp(1.5, 7.0);
            ch.step_up = ch.step_up.clamp(4, 20);
            ch.step_down = ch.step_down.clamp(1, 8);
        }
        self.cross_c2g_temp = self.cross_c2g_temp.clamp(72.0, 92.0);
        self.cross_c2g_ratio = self.cross_c2g_ratio.clamp(0.0, 0.90);
        self.cross_g2c_temp = self.cross_g2c_temp.clamp(65.0, 86.0);
        self.cross_g2c_ratio = self.cross_g2c_ratio.clamp(0.0, 0.90);
    }
}

pub fn eval_curve(points: &[CurvePoint; 5], temp: f64) -> f64 {
    if temp <= points[0].temp as f64 {
        return points[0].pwm as f64;
    }
    for i in 1..points.len() {
        let t0 = points[i - 1].temp as f64;
        let t1 = points[i].temp as f64;
        if temp <= t1 {
            let p0 = points[i - 1].pwm as f64;
            let p1 = points[i].pwm as f64;
            let frac = ((temp - t0) / (t1 - t0).max(1e-6)).clamp(0.0, 1.0);
            return p0 + (p1 - p0) * frac;
        }
    }
    points[points.len() - 1].pwm as f64
}

#[derive(Default)]
struct ChannelState {
    init: bool,
    t_fast: f64,
    t_slow: f64,
    prev_t_fast: f64,
    burst_timer_s: f64,
    eff_temp: f64,
    last_pwm: u8,
    /// For baseline 6-sample rolling average
    ring: VecDeque<f64>,
}

impl ChannelState {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn step_baseline(&mut self, raw_temp: f64, p: &ChannelParams) -> (u8, f64) {
        self.ring.push_back(raw_temp);
        while self.ring.len() > 6 {
            self.ring.pop_front();
        }
        let avg = self.ring.iter().sum::<f64>() / (self.ring.len().max(1) as f64);

        if !self.init {
            self.eff_temp = avg;
            self.last_pwm = eval_curve(&p.points, avg).round() as u8;
            self.init = true;
            return (self.last_pwm, self.eff_temp);
        }

        // Standard hysteresis
        if avg > self.eff_temp {
            self.eff_temp = avg;
        } else if avg < self.eff_temp - p.hyst_down_c {
            self.eff_temp = avg + p.hyst_down_c;
        }

        let target = if raw_temp >= p.fail_safe_c as f64 {
            100.0
        } else {
            eval_curve(&p.points, self.eff_temp)
        };
        let pwm = apply_slew(self.last_pwm, target.round() as u8, p.step_up, p.step_down, p.deadband);
        self.last_pwm = pwm;
        (pwm, self.eff_temp)
    }

    fn step_decoupled(&mut self, raw_temp: f64, dt_s: f64, p: &ChannelParams) -> (u8, f64) {
        if !self.init {
            self.t_fast = raw_temp;
            self.t_slow = raw_temp;
            self.prev_t_fast = raw_temp;
            self.eff_temp = raw_temp;
            self.last_pwm = eval_curve(&p.points, raw_temp).round() as u8;
            self.init = true;
            return (self.last_pwm, self.eff_temp);
        }

        self.prev_t_fast = self.t_fast;
        self.t_fast += p.alpha_fast * (raw_temp - self.t_fast);
        self.t_slow += p.alpha_slow * (raw_temp - self.t_slow);

        // Distinguish short PL2 micro-bursts from sustained heat buildup:
        // If T_fast stays >= 4C above T_slow (or raw_temp >= 85C) for longer than burst_hold_s,
        // smoothly blend from T_slow toward T_fast so fans ramp cleanly for sustained loads
        // while ignoring 1-2s idle bursts.
        let elevated = (self.t_fast - self.t_slow) > 4.0 || raw_temp >= 86.0;
        if elevated {
            self.burst_timer_s = (self.burst_timer_s + dt_s).min(p.burst_hold_s + 2.0);
        } else {
            self.burst_timer_s = (self.burst_timer_s - dt_s * 1.5).max(0.0);
        }

        let blend = if p.burst_hold_s <= 0.05 {
            1.0
        } else if self.burst_timer_s <= p.burst_hold_s {
            // During burst hold, only allow small 15% leak of fast signal
            0.15 * (self.burst_timer_s / p.burst_hold_s)
        } else {
            // Sustained load detected: ramp smoothly to full T_fast within 1.5s
            (0.15 + 0.85 * ((self.burst_timer_s - p.burst_hold_s) / 1.5)).clamp(0.15, 1.0)
        };

        let mut blended = self.t_slow + blend * (self.t_fast - self.t_slow);

        // Positive derivative lead term (only when sustained or fast climb > 2C/s)
        let rate_c_per_s = ((self.t_fast - self.prev_t_fast) / dt_s.max(0.1)).max(0.0);
        if blend > 0.35 || raw_temp >= 85.0 {
            let lead = (rate_c_per_s * p.lead_kd).min(6.0);
            blended += lead;
        }

        // Asymmetric downward hysteresis
        if blended > self.eff_temp {
            self.eff_temp = blended;
        } else if blended < self.eff_temp - p.hyst_down_c {
            self.eff_temp = blended + p.hyst_down_c;
        }

        let target = if raw_temp >= p.fail_safe_c as f64 {
            100.0
        } else {
            eval_curve(&p.points, self.eff_temp)
        };
        let pwm = apply_slew(
            self.last_pwm,
            target.round().clamp(0.0, 100.0) as u8,
            p.step_up,
            p.step_down,
            p.deadband,
        );
        self.last_pwm = pwm;
        (pwm, self.eff_temp)
    }
}

fn apply_slew(prev: u8, target: u8, step_up: u8, step_down: u8, deadband: u8) -> u8 {
    if target == 100 {
        return 100;
    }
    let diff = target as i16 - prev as i16;
    if diff.abs() < deadband as i16 {
        return prev;
    }
    if diff > 0 {
        prev.saturating_add((diff as u8).min(step_up)).min(100)
    } else {
        prev.saturating_sub(((-diff) as u8).min(step_down))
    }
}

pub struct DualFanController {
    pub params: DualControllerParams,
    cpu_state: ChannelState,
    gpu_state: ChannelState,
    last_cpu_out: u8,
    last_gpu_out: u8,
}

impl DualFanController {
    pub fn new(params: DualControllerParams) -> Self {
        Self {
            params,
            cpu_state: ChannelState::default(),
            gpu_state: ChannelState::default(),
            last_cpu_out: 30,
            last_gpu_out: 30,
        }
    }

    pub fn reset(&mut self) {
        self.cpu_state.reset();
        self.gpu_state.reset();
    }

    /// Returns (cpu_pwm, gpu_pwm, cpu_eff_temp, gpu_eff_temp)
    pub fn step(&mut self, cpu_temp: f64, gpu_temp: f64, dt_s: f64) -> (u8, u8, f64, f64) {
        if self.params.linked_baseline {
            // Linked v0.2.1 baseline: uses max(cpu, gpu) into one shared curve
            let ref_t = cpu_temp.max(gpu_temp);
            let (pwm, eff) = self.cpu_state.step_baseline(ref_t, &self.params.cpu);
            self.last_cpu_out = pwm;
            self.last_gpu_out = pwm;
            return (pwm, pwm, eff, eff);
        }

        let (mut cpu_pwm, cpu_eff) =
            self.cpu_state.step_decoupled(cpu_temp, dt_s, &self.params.cpu);
        let (mut gpu_pwm, gpu_eff) =
            self.gpu_state.step_decoupled(gpu_temp, dt_s, &self.params.gpu);

        // Shared heatpipe cross-channel assist (smoothly slewed so GPU fan doesn't jump abruptly)
        if cpu_eff >= self.params.cross_c2g_temp && self.params.cross_c2g_ratio > 0.01 {
            let scale = ((cpu_eff - self.params.cross_c2g_temp) / 6.0).clamp(0.25, 1.0);
            let assist = (cpu_pwm as f64 * self.params.cross_c2g_ratio * scale).round() as u8;
            if assist > gpu_pwm {
                gpu_pwm = apply_slew(
                    self.last_gpu_out.max(gpu_pwm),
                    assist,
                    self.params.gpu.step_up,
                    self.params.gpu.step_down,
                    1,
                );
            }
        }
        if gpu_eff >= self.params.cross_g2c_temp && self.params.cross_g2c_ratio > 0.01 {
            let scale = ((gpu_eff - self.params.cross_g2c_temp) / 6.0).clamp(0.25, 1.0);
            let assist = (gpu_pwm as f64 * self.params.cross_g2c_ratio * scale).round() as u8;
            if assist > cpu_pwm {
                cpu_pwm = apply_slew(
                    self.last_cpu_out.max(cpu_pwm),
                    assist,
                    self.params.cpu.step_up,
                    self.params.cpu.step_down,
                    1,
                );
            }
        }

        self.last_cpu_out = cpu_pwm;
        self.last_gpu_out = gpu_pwm;
        (cpu_pwm, gpu_pwm, cpu_eff, gpu_eff)
    }
}
