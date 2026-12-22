use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::core::curve::CurvePoint;

/// Dynamic scheduler aggressiveness profile (offsets around the verified 10-scenario default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DynamicProfile {
    Quiet,
    Balanced,
    Performance,
}

impl Default for DynamicProfile {
    fn default() -> Self {
        Self::Balanced
    }
}

impl DynamicProfile {
    pub fn pwm_offset(self) -> f64 {
        match self {
            DynamicProfile::Quiet => -6.0,
            DynamicProfile::Balanced => 0.0,
            DynamicProfile::Performance => 6.0,
        }
    }

    pub fn burst_hold_secs(self) -> f64 {
        match self {
            DynamicProfile::Quiet => 3.8,
            DynamicProfile::Balanced => 3.2,
            DynamicProfile::Performance => 2.4,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            DynamicProfile::Quiet => "QUIET",
            DynamicProfile::Balanced => "BALANCED",
            DynamicProfile::Performance => "PERF",
        }
    }
}

/// Deterministic thermal regime nodes in the dynamic routing graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RegimeNode {
    IdleSilent,
    BurstAbsorb,
    CpuSustained,
    GpuDominant,
    DualHeatpipe,
    CooldownDecay,
    EmergencyClamp,
}

impl Default for RegimeNode {
    fn default() -> Self {
        Self::IdleSilent
    }
}

impl RegimeNode {
    pub fn code(self) -> &'static str {
        match self {
            RegimeNode::IdleSilent => "IdleSilent",
            RegimeNode::BurstAbsorb => "BurstAbsorb",
            RegimeNode::CpuSustained => "CpuSustained",
            RegimeNode::GpuDominant => "GpuDominant",
            RegimeNode::DualHeatpipe => "DualHeatpipe",
            RegimeNode::CooldownDecay => "CooldownDecay",
            RegimeNode::EmergencyClamp => "EmergencyClamp",
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SensorInput {
    pub valid: bool,
    pub cpu_temp: u8,
    pub gpu_temp: u8,
    pub cpu_load_pct: f32,
    pub gpu_power_w: f32,
    pub failsafe_temp_c: u8,
    pub min_pwm_pct: u8,
    pub max_pwm_pct: u8,
    pub profile: DynamicProfile,
}

#[derive(Debug, Clone)]
pub struct DynamicOutput {
    pub cpu_pwm: u8,
    pub gpu_pwm: u8,
    pub active_node: RegimeNode,
    pub prev_node: RegimeNode,
    pub blend_alpha: f64,
    pub cpu_saturated: bool,
    pub cpu_t_fast: f64,
    pub cpu_t_slow: f64,
    pub cpu_dt_per_s: f64,
    pub failsafe_active: bool,
    pub transition_count: u32,
    pub last_transition_log: Option<String>,
}

impl Default for DynamicOutput {
    fn default() -> Self {
        Self {
            cpu_pwm: 30,
            gpu_pwm: 25,
            active_node: RegimeNode::IdleSilent,
            prev_node: RegimeNode::IdleSilent,
            blend_alpha: 1.0,
            cpu_saturated: false,
            cpu_t_fast: 50.0,
            cpu_t_slow: 50.0,
            cpu_dt_per_s: 0.0,
            failsafe_active: false,
            transition_count: 0,
            last_transition_log: None,
        }
    }
}

#[derive(Default)]
struct RouterFeatures {
    initialized: bool,
    cpu_temp: u8,
    gpu_temp: u8,
    cpu_load_pct: f32,
    gpu_power_w: f32,
    cpu_t_fast: f64,
    cpu_t_slow: f64,
    cpu_dt_per_s: f64,
    cpu_burst_s: f64,
    cpu_saturated: bool,
    gpu_t_fast: f64,
    gpu_t_slow: f64,
    gpu_dt_per_s: f64,
    last_cpu_pwm: u8,
    last_gpu_pwm: u8,
    failsafe_temp_c: u8,
    profile: DynamicProfile,
}

fn eval_piecewise(pts: &[CurvePoint; 5], temp: f64) -> f64 {
    if temp <= pts[0].temp as f64 {
        return pts[0].pwm as f64;
    }
    for i in 1..pts.len() {
        let t0 = pts[i - 1].temp as f64;
        let t1 = pts[i].temp as f64;
        if temp <= t1 {
            let p0 = pts[i - 1].pwm as f64;
            let p1 = pts[i].pwm as f64;
            let frac = ((temp - t0) / (t1 - t0).max(1e-6)).clamp(0.0, 1.0);
            return p0 + (p1 - p0) * frac;
        }
    }
    pts[pts.len() - 1].pwm as f64
}

/// Static per-node control laws (verified across 10 real-world scenarios + P08 GPU refinement).
fn eval_node_policy(node: RegimeNode, f: &RouterFeatures) -> (f64, f64, u8, u8) {
    let off = f.profile.pwm_offset();
    let (c_raw, g_raw, su, sd) = match node {
        RegimeNode::IdleSilent => {
            let cpu_pts = [
                CurvePoint { temp: 42, pwm: 20 },
                CurvePoint { temp: 55, pwm: 26 },
                CurvePoint { temp: 65, pwm: 34 },
                CurvePoint { temp: 75, pwm: 48 },
                CurvePoint { temp: 85, pwm: 68 },
            ];
            let gpu_pts = [
                CurvePoint { temp: 42, pwm: 18 },
                CurvePoint { temp: 52, pwm: 22 },
                CurvePoint { temp: 62, pwm: 32 },
                CurvePoint { temp: 72, pwm: 55 },
                CurvePoint { temp: 82, pwm: 85 },
            ];
            (
                eval_piecewise(&cpu_pts, f.cpu_t_slow),
                eval_piecewise(&gpu_pts, f.gpu_t_slow),
                4,
                2,
            )
        }
        RegimeNode::BurstAbsorb => {
            let cpu_pts = [
                CurvePoint { temp: 45, pwm: 28 },
                CurvePoint { temp: 62, pwm: 40 },
                CurvePoint { temp: 74, pwm: 54 },
                CurvePoint { temp: 84, pwm: 68 },
                CurvePoint { temp: 93, pwm: 80 },
            ];
            let gpu_pts = [
                CurvePoint { temp: 45, pwm: 20 },
                CurvePoint { temp: 58, pwm: 28 },
                CurvePoint { temp: 68, pwm: 44 },
                CurvePoint { temp: 76, pwm: 68 },
                CurvePoint { temp: 83, pwm: 90 },
            ];
            let eff_cpu = f.cpu_t_slow * 0.85 + f.cpu_t_fast * 0.15;
            (
                eval_piecewise(&cpu_pts, eff_cpu),
                eval_piecewise(&gpu_pts, f.gpu_t_slow),
                4,
                2,
            )
        }
        RegimeNode::CpuSustained => {
            let cpu_pts = [
                CurvePoint { temp: 48, pwm: 32 },
                CurvePoint { temp: 65, pwm: 52 },
                CurvePoint { temp: 76, pwm: 70 },
                CurvePoint { temp: 85, pwm: 84 },
                CurvePoint { temp: 93, pwm: 92 },
            ];
            let gpu_pts = [
                CurvePoint { temp: 45, pwm: 22 },
                CurvePoint { temp: 58, pwm: 32 },
                CurvePoint { temp: 68, pwm: 50 },
                CurvePoint { temp: 76, pwm: 75 },
                CurvePoint { temp: 83, pwm: 95 },
            ];
            let lead = (f.cpu_dt_per_s.max(0.0) * 0.55).min(5.0);
            let mut cpu_pwm = eval_piecewise(&cpu_pts, f.cpu_t_fast + lead);
            if f.cpu_saturated {
                cpu_pwm = cpu_pwm.min(88.0 + (off * 0.5).max(0.0));
            }
            let base_gpu = eval_piecewise(&gpu_pts, f.gpu_t_fast);
            let assist_gpu = if f.cpu_t_fast >= 80.0 {
                (cpu_pwm * 0.46).min(48.0)
            } else {
                0.0
            };
            (cpu_pwm, base_gpu.max(assist_gpu), 6, 3)
        }
        RegimeNode::GpuDominant => {
            // Refined from P08_AI_GPU_Compute: 75C point raised to 86% to hold GPU <= 74C
            let cpu_pts = [
                CurvePoint { temp: 48, pwm: 28 },
                CurvePoint { temp: 66, pwm: 44 },
                CurvePoint { temp: 78, pwm: 62 },
                CurvePoint { temp: 86, pwm: 76 },
                CurvePoint { temp: 94, pwm: 88 },
            ];
            let gpu_pts = [
                CurvePoint { temp: 48, pwm: 30 },
                CurvePoint { temp: 60, pwm: 50 },
                CurvePoint { temp: 69, pwm: 70 },
                CurvePoint { temp: 75, pwm: 86 },
                CurvePoint { temp: 82, pwm: 100 },
            ];
            let g_lead = (f.gpu_dt_per_s.max(0.0) * 0.45).min(4.0);
            let gpu_pwm = eval_piecewise(&gpu_pts, f.gpu_t_fast + g_lead);
            let base_cpu = eval_piecewise(&cpu_pts, f.cpu_t_slow * 0.5 + f.cpu_t_fast * 0.5);
            let assist_cpu = if f.gpu_t_fast >= 72.0 {
                gpu_pwm * 0.42
            } else {
                0.0
            };
            (base_cpu.max(assist_cpu), gpu_pwm, 6, 3)
        }
        RegimeNode::DualHeatpipe => {
            let cpu_pts = [
                CurvePoint { temp: 50, pwm: 42 },
                CurvePoint { temp: 68, pwm: 62 },
                CurvePoint { temp: 78, pwm: 78 },
                CurvePoint { temp: 86, pwm: 88 },
                CurvePoint { temp: 94, pwm: 94 },
            ];
            let gpu_pts = [
                CurvePoint { temp: 50, pwm: 38 },
                CurvePoint { temp: 62, pwm: 58 },
                CurvePoint { temp: 71, pwm: 74 },
                CurvePoint { temp: 77, pwm: 88 },
                CurvePoint { temp: 83, pwm: 100 },
            ];
            let mut cpu_pwm =
                eval_piecewise(&cpu_pts, f.cpu_t_fast + (f.cpu_dt_per_s.max(0.0) * 0.4).min(4.0));
            if f.cpu_saturated && f.gpu_temp <= 78 {
                cpu_pwm = cpu_pwm.min(90.0 + (off * 0.5).max(0.0));
            }
            let gpu_pwm =
                eval_piecewise(&gpu_pts, f.gpu_t_fast + (f.gpu_dt_per_s.max(0.0) * 0.4).min(4.0));
            let c_out = cpu_pwm.max(gpu_pwm * 0.65);
            let g_out = gpu_pwm.max(cpu_pwm * 0.62);
            (c_out, g_out, 7, 3)
        }
        RegimeNode::CooldownDecay => {
            let cpu_pts = [
                CurvePoint { temp: 45, pwm: 24 },
                CurvePoint { temp: 60, pwm: 38 },
                CurvePoint { temp: 72, pwm: 52 },
                CurvePoint { temp: 84, pwm: 66 },
                CurvePoint { temp: 92, pwm: 78 },
            ];
            let gpu_pts = [
                CurvePoint { temp: 45, pwm: 22 },
                CurvePoint { temp: 58, pwm: 34 },
                CurvePoint { temp: 68, pwm: 48 },
                CurvePoint { temp: 76, pwm: 64 },
                CurvePoint { temp: 84, pwm: 80 },
            ];
            (
                eval_piecewise(&cpu_pts, f.cpu_t_slow),
                eval_piecewise(&gpu_pts, f.gpu_t_slow),
                4,
                2,
            )
        }
        RegimeNode::EmergencyClamp => return (100.0, 100.0, 25, 2),
    };

    (
        (c_raw + off).clamp(0.0, 100.0),
        (g_raw + off).clamp(0.0, 100.0),
        su,
        sd,
    )
}

/// Deterministic regime router with Schmitt-trigger hysteresis on BurstAbsorb <-> CooldownDecay.
fn select_target_regime(current: RegimeNode, f: &RouterFeatures) -> RegimeNode {
    let fs_temp = f.failsafe_temp_c.clamp(94, 100);
    if f.cpu_temp >= fs_temp || f.gpu_temp >= 90 {
        return RegimeNode::EmergencyClamp;
    }

    let gpu_heavy = f.gpu_power_w >= 42.0 || (f.gpu_t_fast >= 66.0 && f.gpu_power_w >= 30.0);
    let burst_hold = f.profile.burst_hold_secs();
    let cpu_sustained = (f.cpu_burst_s >= burst_hold && f.cpu_t_fast >= 78.0)
        || (f.cpu_load_pct >= 62.0 && f.cpu_t_slow >= 80.0);

    if gpu_heavy && (cpu_sustained || f.cpu_load_pct >= 45.0) {
        return RegimeNode::DualHeatpipe;
    }
    if gpu_heavy {
        return RegimeNode::GpuDominant;
    }
    if cpu_sustained {
        return RegimeNode::CpuSustained;
    }

    // Schmitt-trigger hysteresis on BurstAbsorb <-> CooldownDecay to prevent light-load ping-pong
    let burst_enter = f.cpu_temp >= 82
        || (f.cpu_t_fast - f.cpu_t_slow) >= 4.5
        || f.cpu_dt_per_s >= 3.5
        || f.cpu_load_pct >= 40.0;
    let burst_stay = f.cpu_temp >= 72
        || (f.cpu_t_fast - f.cpu_t_slow) >= 2.0
        || f.cpu_load_pct >= 25.0;

    if (current == RegimeNode::BurstAbsorb && burst_stay) || burst_enter {
        return RegimeNode::BurstAbsorb;
    }

    if f.cpu_t_slow >= 62.0 || f.gpu_t_slow >= 58.0 {
        return RegimeNode::CooldownDecay;
    }

    RegimeNode::IdleSilent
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

/// Dedicated background router thread (`tuf-dyn-router`, 250ms cadence) that asynchronously
/// tracks thermal features, routes regime nodes with bumpless cross-fading, and outputs
/// slewed dual-channel PWM targets to the HardwareWorker (sole EC writer).
pub struct DynamicSchedulerWorker {
    stop: Arc<AtomicBool>,
    reset: Arc<AtomicBool>,
    input: Arc<Mutex<SensorInput>>,
    output: Arc<Mutex<DynamicOutput>>,
    handle: Option<JoinHandle<()>>,
}

impl DynamicSchedulerWorker {
    pub fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let reset = Arc::new(AtomicBool::new(false));
        let input = Arc::new(Mutex::new(SensorInput::default()));
        let output = Arc::new(Mutex::new(DynamicOutput::default()));

        let stop_bg = Arc::clone(&stop);
        let reset_bg = Arc::clone(&reset);
        let input_bg = Arc::clone(&input);
        let output_bg = Arc::clone(&output);

        let handle = thread::Builder::new()
            .name("tuf-dyn-router".into())
            .spawn(move || router_loop(stop_bg, reset_bg, input_bg, output_bg))
            .expect("Failed to spawn dynamic thermal router thread");

        Self {
            stop,
            reset,
            input,
            output,
            handle: Some(handle),
        }
    }

    pub fn feed(&self, inp: SensorInput) {
        if let Ok(mut guard) = self.input.lock() {
            *guard = inp;
        }
    }

    pub fn reset(&self) {
        self.reset.store(true, Ordering::Release);
    }

    pub fn latest(&self) -> DynamicOutput {
        if let Ok(mut guard) = self.output.lock() {
            let mut cloned = guard.clone();
            // Consume one-shot transition log
            cloned.last_transition_log = guard.last_transition_log.take();
            cloned
        } else {
            DynamicOutput::default()
        }
    }
}

impl Drop for DynamicSchedulerWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn router_loop(
    stop: Arc<AtomicBool>,
    reset: Arc<AtomicBool>,
    input: Arc<Mutex<SensorInput>>,
    output: Arc<Mutex<DynamicOutput>>,
) {
    let mut f = RouterFeatures::default();
    let mut active_node = RegimeNode::IdleSilent;
    let mut prev_node = RegimeNode::IdleSilent;
    let mut last_switch = Instant::now();
    let mut last_tick = Instant::now();
    let mut sat_timer_s = 0.0f64;
    let mut transition_count = 0u32;
    let mut cur_cpu_pwm = 30u8;
    let mut cur_gpu_pwm = 25u8;

    while !stop.load(Ordering::Relaxed) {
        let tick = Instant::now();
        let dt = last_tick.elapsed().as_secs_f64().clamp(0.05, 1.0);
        last_tick = tick;

        let inp = *input.lock().unwrap();
        if inp.valid {
            if reset.swap(false, Ordering::AcqRel) || !f.initialized {
                f.initialized = true;
                f.cpu_t_fast = inp.cpu_temp as f64;
                f.cpu_t_slow = inp.cpu_temp as f64;
                f.gpu_t_fast = inp.gpu_temp as f64;
                f.gpu_t_slow = inp.gpu_temp as f64;
                f.cpu_dt_per_s = 0.0;
                f.gpu_dt_per_s = 0.0;
                f.cpu_burst_s = 0.0;
                f.cpu_saturated = false;
                sat_timer_s = 0.0;
                active_node = RegimeNode::IdleSilent;
                prev_node = RegimeNode::IdleSilent;
                last_switch = Instant::now();
            } else {
                let prev_cf = f.cpu_t_fast;
                let prev_gf = f.gpu_t_fast;
                f.cpu_t_fast += 0.42 * (inp.cpu_temp as f64 - f.cpu_t_fast);
                f.cpu_t_slow += 0.075 * (inp.cpu_temp as f64 - f.cpu_t_slow);
                f.gpu_t_fast += 0.35 * (inp.gpu_temp as f64 - f.gpu_t_fast);
                f.gpu_t_slow += 0.12 * (inp.gpu_temp as f64 - f.gpu_t_slow);
                f.cpu_dt_per_s = (f.cpu_t_fast - prev_cf) / dt;
                f.gpu_dt_per_s = (f.gpu_t_fast - prev_gf) / dt;

                if inp.cpu_load_pct >= 48.0 || (f.cpu_t_fast - f.cpu_t_slow) >= 4.0 {
                    f.cpu_burst_s = (f.cpu_burst_s + dt).min(30.0);
                } else {
                    f.cpu_burst_s = (f.cpu_burst_s - dt * 1.8).max(0.0);
                }

                if f.last_cpu_pwm >= 82 && inp.cpu_temp >= 93 && f.cpu_dt_per_s.abs() < 1.2 {
                    sat_timer_s = (sat_timer_s + dt).min(10.0);
                } else {
                    sat_timer_s = (sat_timer_s - dt * 1.5).max(0.0);
                }
                f.cpu_saturated = sat_timer_s >= 2.0;
            }

            f.cpu_temp = inp.cpu_temp;
            f.gpu_temp = inp.gpu_temp;
            f.cpu_load_pct = inp.cpu_load_pct;
            f.gpu_power_w = inp.gpu_power_w;
            f.failsafe_temp_c = inp.failsafe_temp_c;
            f.profile = inp.profile;

            let candidate = select_target_regime(active_node, &f);
            let dwell_s = last_switch.elapsed().as_secs_f64();
            let min_dwell = if active_node == RegimeNode::BurstAbsorb
                && candidate == RegimeNode::CooldownDecay
            {
                2.5
            } else {
                1.5
            };
            let allow_switch = candidate != active_node
                && (candidate == RegimeNode::EmergencyClamp
                    || active_node == RegimeNode::IdleSilent
                    || dwell_s >= min_dwell);

            let mut tr_log = None;
            if allow_switch {
                prev_node = active_node;
                active_node = candidate;
                last_switch = Instant::now();
                transition_count += 1;
                tr_log = Some(format!(
                    "动态调度切换: {} -> {} (CPU {}°C/{:.0}%, GPU {}°C/{:.0}W)",
                    prev_node.code(),
                    active_node.code(),
                    f.cpu_temp,
                    f.cpu_load_pct,
                    f.gpu_temp,
                    f.gpu_power_w
                ));
            }

            let alpha = if active_node == RegimeNode::EmergencyClamp {
                1.0
            } else {
                (last_switch.elapsed().as_secs_f64() / 2.5).clamp(0.0, 1.0)
            };

            let (c_new, g_new, su_new, sd_new) = eval_node_policy(active_node, &f);
            let (c_old, g_old, _, _) = eval_node_policy(prev_node, &f);
            let c_blend = c_old * (1.0 - alpha) + c_new * alpha;
            let g_blend = g_old * (1.0 - alpha) + g_new * alpha;

            let min_p = inp.min_pwm_pct.min(90);
            let max_p = inp.max_pwm_pct.max(min_p).min(100);
            let c_tgt = if active_node == RegimeNode::EmergencyClamp {
                100
            } else {
                (c_blend.round() as u8).clamp(min_p, max_p)
            };
            let g_tgt = if active_node == RegimeNode::EmergencyClamp {
                100
            } else {
                (g_blend.round() as u8).clamp(min_p, max_p)
            };

            cur_cpu_pwm = apply_slew(cur_cpu_pwm, c_tgt, su_new, sd_new, 2);
            cur_gpu_pwm = apply_slew(cur_gpu_pwm, g_tgt, su_new, sd_new, 2);
            f.last_cpu_pwm = cur_cpu_pwm;
            f.last_gpu_pwm = cur_gpu_pwm;

            if let Ok(mut out) = output.lock() {
                out.cpu_pwm = cur_cpu_pwm;
                out.gpu_pwm = cur_gpu_pwm;
                out.active_node = active_node;
                out.prev_node = prev_node;
                out.blend_alpha = alpha;
                out.cpu_saturated = f.cpu_saturated;
                out.cpu_t_fast = f.cpu_t_fast;
                out.cpu_t_slow = f.cpu_t_slow;
                out.cpu_dt_per_s = f.cpu_dt_per_s;
                out.failsafe_active = active_node == RegimeNode::EmergencyClamp;
                out.transition_count = transition_count;
                if tr_log.is_some() {
                    out.last_transition_log = tr_log;
                }
            }
        }

        let spent = tick.elapsed();
        if spent < Duration::from_millis(250) {
            thread::sleep(Duration::from_millis(250) - spent);
        }
    }
}
