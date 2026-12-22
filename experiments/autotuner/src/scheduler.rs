use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::controller::{eval_curve, CurvePoint};
use crate::hardware::{AtkAcpi, CpuLoad, Nvml, WinIo};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RegimeNode {
    IdleSilent,
    BurstAbsorb,
    CpuSustained,
    GpuDominant,
    DualHeatpipe,
    CooldownDecay,
    EmergencyClamp,
}

impl RegimeNode {
    pub fn as_str(self) -> &'static str {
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

impl fmt::Display for RegimeNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThermalFeatures {
    pub initialized: bool,
    pub cpu_temp: u8,
    pub gpu_temp: u8,
    pub cpu_rpm: u32,
    pub gpu_rpm: u32,
    pub cpu_load_pct: f32,
    pub gpu_power_w: f32,
    pub cpu_t_fast: f64,
    pub cpu_t_slow: f64,
    pub cpu_dt_per_s: f64,
    pub cpu_burst_s: f64,
    pub cpu_saturated: bool,
    pub gpu_t_fast: f64,
    pub gpu_t_slow: f64,
    pub gpu_dt_per_s: f64,
    pub gpu_active_s: f64,
    pub last_cpu_pwm: u8,
    pub last_gpu_pwm: u8,
}

impl Default for ThermalFeatures {
    fn default() -> Self {
        Self {
            initialized: false,
            cpu_temp: 50,
            gpu_temp: 45,
            cpu_rpm: 0,
            gpu_rpm: 0,
            cpu_load_pct: 0.0,
            gpu_power_w: 0.0,
            cpu_t_fast: 50.0,
            cpu_t_slow: 50.0,
            cpu_dt_per_s: 0.0,
            cpu_burst_s: 0.0,
            cpu_saturated: false,
            gpu_t_fast: 45.0,
            gpu_t_slow: 45.0,
            gpu_dt_per_s: 0.0,
            gpu_active_s: 0.0,
            last_cpu_pwm: 30,
            last_gpu_pwm: 25,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulerCommand {
    pub cpu_pwm_target: u8,
    pub gpu_pwm_target: u8,
    pub active_node: RegimeNode,
    pub prev_node: RegimeNode,
    pub blend_alpha: f64,
    pub step_up: u8,
    pub step_down: u8,
    pub reason: String,
    pub transition_count: u32,
}

impl Default for SchedulerCommand {
    fn default() -> Self {
        Self {
            cpu_pwm_target: 30,
            gpu_pwm_target: 25,
            active_node: RegimeNode::IdleSilent,
            prev_node: RegimeNode::IdleSilent,
            blend_alpha: 1.0,
            step_up: 8,
            step_down: 3,
            reason: "init".into(),
            transition_count: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DynamicSampleRow {
    pub elapsed_s: f64,
    pub scenario: String,
    pub active_node: String,
    pub prev_node: String,
    pub blend_alpha: f64,
    pub transition_count: u32,
    pub cpu_temp: u8,
    pub gpu_temp: u8,
    pub cpu_rpm: u32,
    pub gpu_rpm: u32,
    pub cpu_pwm: u8,
    pub gpu_pwm: u8,
    pub cpu_load_pct: f32,
    pub gpu_power_w: f32,
    pub cpu_t_fast: f64,
    pub cpu_t_slow: f64,
    pub cpu_dt_per_s: f64,
    pub cpu_burst_s: f64,
    pub cpu_saturated: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransitionEvent {
    pub elapsed_s: f64,
    pub scenario: String,
    pub from: String,
    pub to: String,
    pub reason: String,
}

/// Static control-law primitives evaluated per regime node.
/// Every node is deterministic and interpretable; dynamic routing selects & blends them.
fn eval_node_policy(node: RegimeNode, f: &ThermalFeatures) -> (f64, f64, u8, u8) {
    match node {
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
                eval_curve(&cpu_pts, f.cpu_t_slow),
                eval_curve(&gpu_pts, f.gpu_t_slow),
                4,
                2,
            )
        }

        RegimeNode::BurstAbsorb => {
            // Absorb short PL2 spikes using slow EMA on CPU and keep GPU fan decoupled & quiet!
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
            // Only mild leak of T_fast so fans never hunt during 2-3s sawtooth spikes
            let eff_cpu = f.cpu_t_slow * 0.85 + f.cpu_t_fast * 0.15;
            (
                eval_curve(&cpu_pts, eff_cpu),
                eval_curve(&gpu_pts, f.gpu_t_slow),
                4,
                2,
            )
        }

        RegimeNode::CpuSustained => {
            // Sustained CPU load with GPU idle: strong CPU cooling + moderate shared-heatpipe borrow,
            // with thermal-wall saturation cap so we don't roar at 100% when 95C wall won't budge.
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
            let mut cpu_pwm = eval_curve(&cpu_pts, f.cpu_t_fast + lead);
            // If CPU is thermally saturated at 95C wall, cap at acoustic sweet-spot (88%)
            if f.cpu_saturated {
                cpu_pwm = cpu_pwm.min(88.0);
            }
            let base_gpu = eval_curve(&gpu_pts, f.gpu_t_fast);
            // Shared heatpipe assist: borrow 46% of CPU PWM (capped at 46% when GPU is cool)
            let assist_gpu = if f.cpu_t_fast >= 80.0 {
                (cpu_pwm * 0.46).min(46.0)
            } else {
                0.0
            };
            (cpu_pwm, base_gpu.max(assist_gpu), 6, 3)
        }

        RegimeNode::GpuDominant => {
            // Heavy RTX 3060 load (>42W): prioritize GPU thermal control, keep CPU calm unless hot
            let cpu_pts = [
                CurvePoint { temp: 48, pwm: 28 },
                CurvePoint { temp: 66, pwm: 44 },
                CurvePoint { temp: 78, pwm: 62 },
                CurvePoint { temp: 86, pwm: 76 },
                CurvePoint { temp: 94, pwm: 88 },
            ];
            let gpu_pts = [
                CurvePoint { temp: 48, pwm: 30 },
                CurvePoint { temp: 60, pwm: 48 },
                CurvePoint { temp: 69, pwm: 66 },
                CurvePoint { temp: 75, pwm: 80 },
                CurvePoint { temp: 82, pwm: 98 },
            ];
            let g_lead = (f.gpu_dt_per_s.max(0.0) * 0.45).min(4.0);
            let gpu_pwm = eval_curve(&gpu_pts, f.gpu_t_fast + g_lead);
            let base_cpu = eval_curve(&cpu_pts, f.cpu_t_slow * 0.5 + f.cpu_t_fast * 0.5);
            let assist_cpu = if f.gpu_t_fast >= 72.0 {
                gpu_pwm * 0.42
            } else {
                0.0
            };
            (base_cpu.max(assist_cpu), gpu_pwm, 6, 3)
        }

        RegimeNode::DualHeatpipe => {
            // Simultaneous CPU + GPU heavy load: proactive dual-channel heatpipe cooling
            let cpu_pts = [
                CurvePoint { temp: 50, pwm: 42 },
                CurvePoint { temp: 68, pwm: 62 },
                CurvePoint { temp: 78, pwm: 78 },
                CurvePoint { temp: 86, pwm: 88 },
                CurvePoint { temp: 94, pwm: 94 },
            ];
            let gpu_pts = [
                CurvePoint { temp: 50, pwm: 38 },
                CurvePoint { temp: 62, pwm: 56 },
                CurvePoint { temp: 71, pwm: 72 },
                CurvePoint { temp: 77, pwm: 84 },
                CurvePoint { temp: 83, pwm: 98 },
            ];
            let mut cpu_pwm = eval_curve(&cpu_pts, f.cpu_t_fast + (f.cpu_dt_per_s.max(0.0) * 0.4).min(4.0));
            if f.cpu_saturated && f.gpu_temp <= 78 {
                cpu_pwm = cpu_pwm.min(90.0);
            }
            let gpu_pwm = eval_curve(&gpu_pts, f.gpu_t_fast + (f.gpu_dt_per_s.max(0.0) * 0.4).min(4.0));
            let c_out = cpu_pwm.max(gpu_pwm * 0.65);
            let g_out = gpu_pwm.max(cpu_pwm * 0.62);
            (c_out, g_out, 7, 3)
        }

        RegimeNode::CooldownDecay => {
            // Load dropped, gently purge heatpipe residual heat without abrupt drop or rebound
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
                eval_curve(&cpu_pts, f.cpu_t_slow),
                eval_curve(&gpu_pts, f.gpu_t_slow),
                4,
                2,
            )
        }

        RegimeNode::EmergencyClamp => (100.0, 100.0, 25, 2),
    }
}

/// Deterministic regime router: maps live multi-dimensional state S(t) -> target RegimeNode + reason.
fn select_target_regime(f: &ThermalFeatures) -> (RegimeNode, String) {
    // 1. Hard safety guard (instant)
    if f.cpu_temp >= 98 || f.gpu_temp >= 90 {
        return (
            RegimeNode::EmergencyClamp,
            format!("safety CPU={}°C GPU={}°C", f.cpu_temp, f.gpu_temp),
        );
    }

    let gpu_heavy = f.gpu_power_w >= 42.0 || (f.gpu_t_fast >= 66.0 && f.gpu_power_w >= 30.0);
    let cpu_sustained = (f.cpu_burst_s >= 3.2 && f.cpu_t_fast >= 78.0)
        || (f.cpu_load_pct >= 62.0 && f.cpu_t_slow >= 80.0);

    // 2. Dual heatpipe saturation
    if gpu_heavy && (cpu_sustained || f.cpu_load_pct >= 45.0) {
        return (
            RegimeNode::DualHeatpipe,
            format!(
                "dual GPU={:.0}W/{}°C CPU_load={:.0}%/{}°C",
                f.gpu_power_w, f.gpu_temp, f.cpu_load_pct, f.cpu_temp
            ),
        );
    }

    // 3. GPU dominant (gaming / compute)
    if gpu_heavy {
        return (
            RegimeNode::GpuDominant,
            format!("gpu_dom GPU={:.0}W/{}°C", f.gpu_power_w, f.gpu_temp),
        );
    }

    // 4. CPU sustained heavy load (GPU idle)
    if cpu_sustained {
        return (
            RegimeNode::CpuSustained,
            format!(
                "cpu_sust burst={:.1}s load={:.0}% sat={}",
                f.cpu_burst_s, f.cpu_load_pct, f.cpu_saturated
            ),
        );
    }

    // 5. Short CPU burst / sawtooth absorption
    if f.cpu_temp >= 76
        || (f.cpu_t_fast - f.cpu_t_slow) >= 3.5
        || f.cpu_dt_per_s >= 2.5
        || f.cpu_load_pct >= 35.0
    {
        return (
            RegimeNode::BurstAbsorb,
            format!(
                "burst CPU={}°C dT={:+.1}/s hold={:.1}s",
                f.cpu_temp, f.cpu_dt_per_s, f.cpu_burst_s
            ),
        );
    }

    // 6. Cooldown decay (low load/power, residual heatpipe warmth)
    if f.cpu_t_slow >= 62.0 || f.gpu_t_slow >= 58.0 {
        return (
            RegimeNode::CooldownDecay,
            format!("cooldown slow={:.0}/{:.0}°C", f.cpu_t_slow, f.gpu_t_slow),
        );
    }

    // 7. Quiet idle
    (
        RegimeNode::IdleSilent,
        format!("idle CPU={}°C GPU={}°C", f.cpu_temp, f.gpu_temp),
    )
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

/// 3-thread asynchronous Dynamic Thermal Scheduler:
/// - Thread 1 (Telemetry, 200ms): sensor acquisition + dynamic feature extraction
/// - Thread 2 (Router, 250ms): regime graph routing + bumpless cross-fade blending
/// - Thread 3 (Actuator, 500ms): sole EC PWM writer + slew limiting + trace capture
pub struct DynamicThermalScheduler {
    stop: Arc<AtomicBool>,
    recording: Arc<AtomicBool>,
    active_scenario: Arc<RwLock<String>>,
    reset_signal: Arc<AtomicBool>,
    features: Arc<RwLock<ThermalFeatures>>,
    _command: Arc<RwLock<SchedulerCommand>>,
    trace: Arc<Mutex<Vec<DynamicSampleRow>>>,
    transitions: Arc<Mutex<Vec<TransitionEvent>>>,
    threads: Vec<JoinHandle<()>>,
    _start_instant: Instant,
}

impl DynamicThermalScheduler {
    pub fn start(
        winio: Arc<Mutex<WinIo>>,
        atk: Arc<Mutex<AtkAcpi>>,
        nvml: Arc<Mutex<Nvml>>,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let recording = Arc::new(AtomicBool::new(false));
        let active_scenario = Arc::new(RwLock::new("Cooldown".to_string()));
        let reset_signal = Arc::new(AtomicBool::new(false));
        let features = Arc::new(RwLock::new(ThermalFeatures::default()));
        let command = Arc::new(RwLock::new(SchedulerCommand::default()));
        let trace = Arc::new(Mutex::new(Vec::new()));
        let transitions = Arc::new(Mutex::new(Vec::new()));
        let start_instant = Instant::now();

        let mut threads = Vec::new();

        // --- Thread 1: Telemetry & Feature Extractor (200ms) ---
        {
            let stop = Arc::clone(&stop);
            let reset = Arc::clone(&reset_signal);
            let winio = Arc::clone(&winio);
            let atk = Arc::clone(&atk);
            let nvml = Arc::clone(&nvml);
            let features = Arc::clone(&features);
            threads.push(thread::spawn(move || {
                let mut cpu_load = CpuLoad::new();
                let _ = cpu_load.sample();
                let mut last_tick = Instant::now();
                let mut sat_timer_s = 0.0f64;

                while !stop.load(Ordering::Relaxed) {
                    let tick = Instant::now();
                    let dt = last_tick.elapsed().as_secs_f64().clamp(0.05, 1.0);
                    last_tick = tick;

                    let (w_crpm, w_grpm, w_ctemp, w_gtemp) = {
                        let guard = winio.lock().unwrap();
                        guard.read()
                    };
                    let (a_crpm, a_grpm) = if w_crpm.is_none() || w_grpm.is_none() {
                        atk.lock().unwrap().read_rpm()
                    } else {
                        (None, None)
                    };
                    let (nv_temp, nv_power) = {
                        let ng = nvml.lock().unwrap();
                        (ng.gpu_temp(), ng.gpu_power_w())
                    };
                    let load = cpu_load.sample();

                    let cpu_temp = w_ctemp.unwrap_or(50);
                    let gpu_temp = nv_temp.or(w_gtemp).unwrap_or(45);
                    let cpu_rpm = w_crpm.or(a_crpm).unwrap_or(0);
                    let gpu_rpm = w_grpm.or(a_grpm).unwrap_or(0);

                    {
                        let mut f = features.write().unwrap();
                        if reset.swap(false, Ordering::AcqRel) || !f.initialized {
                            f.initialized = true;
                            f.cpu_t_fast = cpu_temp as f64;
                            f.cpu_t_slow = cpu_temp as f64;
                            f.gpu_t_fast = gpu_temp as f64;
                            f.gpu_t_slow = gpu_temp as f64;
                            f.cpu_dt_per_s = 0.0;
                            f.gpu_dt_per_s = 0.0;
                            f.cpu_burst_s = 0.0;
                            f.gpu_active_s = 0.0;
                            f.cpu_saturated = false;
                            sat_timer_s = 0.0;
                        } else {
                            let prev_cf = f.cpu_t_fast;
                            let prev_gf = f.gpu_t_fast;
                            f.cpu_t_fast += 0.42 * (cpu_temp as f64 - f.cpu_t_fast);
                            f.cpu_t_slow += 0.075 * (cpu_temp as f64 - f.cpu_t_slow);
                            f.gpu_t_fast += 0.35 * (gpu_temp as f64 - f.gpu_t_fast);
                            f.gpu_t_slow += 0.12 * (gpu_temp as f64 - f.gpu_t_slow);
                            f.cpu_dt_per_s = (f.cpu_t_fast - prev_cf) / dt;
                            f.gpu_dt_per_s = (f.gpu_t_fast - prev_gf) / dt;

                            // Burst vs sustained load timer
                            if load >= 48.0 || (f.cpu_t_fast - f.cpu_t_slow) >= 4.0 {
                                f.cpu_burst_s = (f.cpu_burst_s + dt).min(30.0);
                            } else {
                                f.cpu_burst_s = (f.cpu_burst_s - dt * 1.8).max(0.0);
                            }

                            if nv_power >= 40.0 || gpu_temp >= 65 {
                                f.gpu_active_s = (f.gpu_active_s + dt).min(30.0);
                            } else {
                                f.gpu_active_s = (f.gpu_active_s - dt * 1.5).max(0.0);
                            }

                            // Thermal-wall saturation detector (prevents wasted 100% roar at 95C wall)
                            if f.last_cpu_pwm >= 82 && cpu_temp >= 93 && f.cpu_dt_per_s.abs() < 1.2 {
                                sat_timer_s = (sat_timer_s + dt).min(10.0);
                            } else {
                                sat_timer_s = (sat_timer_s - dt * 1.5).max(0.0);
                            }
                            f.cpu_saturated = sat_timer_s >= 2.0;
                        }

                        f.cpu_temp = cpu_temp;
                        f.gpu_temp = gpu_temp;
                        f.cpu_rpm = cpu_rpm;
                        f.gpu_rpm = gpu_rpm;
                        f.cpu_load_pct = load;
                        f.gpu_power_w = nv_power;
                    }

                    let spent = tick.elapsed();
                    if spent < Duration::from_millis(200) {
                        thread::sleep(Duration::from_millis(200) - spent);
                    }
                }
            }));
        }

        // --- Thread 2: Dynamic Regime Router (250ms) ---
        {
            let stop = Arc::clone(&stop);
            let recording = Arc::clone(&recording);
            let active_scenario = Arc::clone(&active_scenario);
            let features = Arc::clone(&features);
            let command = Arc::clone(&command);
            let transitions = Arc::clone(&transitions);
            let t0 = start_instant;
            threads.push(thread::spawn(move || {
                let mut active_node = RegimeNode::IdleSilent;
                let mut prev_node = RegimeNode::IdleSilent;
                let mut last_switch = Instant::now();
                let mut transition_count = 0u32;
                let mut active_reason = "init".to_string();

                while !stop.load(Ordering::Relaxed) {
                    let tick = Instant::now();
                    let f = features.read().unwrap().clone();
                    if f.initialized {
                        let (candidate, reason) = select_target_regime(&f);
                        let dwell_s = last_switch.elapsed().as_secs_f64();
                        let allow_switch = candidate != active_node
                            && (candidate == RegimeNode::EmergencyClamp
                                || active_node == RegimeNode::IdleSilent
                                || dwell_s >= 1.5);

                        if allow_switch {
                            prev_node = active_node;
                            active_node = candidate;
                            last_switch = Instant::now();
                            transition_count += 1;
                            active_reason = reason.clone();

                            if recording.load(Ordering::Relaxed) {
                                let sc = active_scenario.read().unwrap().clone();
                                transitions.lock().unwrap().push(TransitionEvent {
                                    elapsed_s: t0.elapsed().as_secs_f64(),
                                    scenario: sc,
                                    from: prev_node.as_str().to_string(),
                                    to: active_node.as_str().to_string(),
                                    reason,
                                });
                            }
                        }

                        // Bumpless Transfer: cross-fade over 2.5s after a regime switch
                        let alpha = if active_node == RegimeNode::EmergencyClamp {
                            1.0
                        } else {
                            (last_switch.elapsed().as_secs_f64() / 2.5).clamp(0.0, 1.0)
                        };

                        let (c_new, g_new, su_new, sd_new) = eval_node_policy(active_node, &f);
                        let (c_old, g_old, _, _) = eval_node_policy(prev_node, &f);

                        let c_blend = c_old * (1.0 - alpha) + c_new * alpha;
                        let g_blend = g_old * (1.0 - alpha) + g_new * alpha;

                        let mut cmd = command.write().unwrap();
                        cmd.cpu_pwm_target = c_blend.round().clamp(0.0, 100.0) as u8;
                        cmd.gpu_pwm_target = g_blend.round().clamp(0.0, 100.0) as u8;
                        cmd.active_node = active_node;
                        cmd.prev_node = prev_node;
                        cmd.blend_alpha = alpha;
                        cmd.step_up = su_new;
                        cmd.step_down = sd_new;
                        cmd.reason = active_reason.clone();
                        cmd.transition_count = transition_count;
                    }

                    let spent = tick.elapsed();
                    if spent < Duration::from_millis(250) {
                        thread::sleep(Duration::from_millis(250) - spent);
                    }
                }
            }));
        }

        // --- Thread 3: Actuator & Watchdog (500ms, sole EC writer during active recording) ---
        {
            let stop = Arc::clone(&stop);
            let recording = Arc::clone(&recording);
            let active_scenario = Arc::clone(&active_scenario);
            let winio = Arc::clone(&winio);
            let features = Arc::clone(&features);
            let command = Arc::clone(&command);
            let trace = Arc::clone(&trace);
            let t0 = start_instant;
            threads.push(thread::spawn(move || {
                let mut cur_cpu_pwm = 30u8;
                let mut cur_gpu_pwm = 25u8;

                while !stop.load(Ordering::Relaxed) {
                    let tick = Instant::now();
                    if recording.load(Ordering::Relaxed) {
                        let cmd = command.read().unwrap().clone();
                        let f = features.read().unwrap().clone();

                        if f.initialized {
                            let mut next_c = apply_slew(
                                cur_cpu_pwm,
                                cmd.cpu_pwm_target,
                                cmd.step_up,
                                cmd.step_down,
                                2,
                            );
                            let mut next_g = apply_slew(
                                cur_gpu_pwm,
                                cmd.gpu_pwm_target,
                                cmd.step_up,
                                cmd.step_down,
                                2,
                            );
                            if f.cpu_temp >= 98 || f.gpu_temp >= 92 {
                                next_c = 100;
                                next_g = 100;
                            }

                            {
                                let mut wg = winio.lock().unwrap();
                                wg.set_pwm(next_c, next_g);
                            }
                            cur_cpu_pwm = next_c;
                            cur_gpu_pwm = next_g;
                            {
                                let mut fg = features.write().unwrap();
                                fg.last_cpu_pwm = cur_cpu_pwm;
                                fg.last_gpu_pwm = cur_gpu_pwm;
                            }

                            let sc = active_scenario.read().unwrap().clone();
                            trace.lock().unwrap().push(DynamicSampleRow {
                                elapsed_s: t0.elapsed().as_secs_f64(),
                                scenario: sc,
                                active_node: cmd.active_node.as_str().to_string(),
                                prev_node: cmd.prev_node.as_str().to_string(),
                                blend_alpha: cmd.blend_alpha,
                                transition_count: cmd.transition_count,
                                cpu_temp: f.cpu_temp,
                                gpu_temp: f.gpu_temp,
                                cpu_rpm: f.cpu_rpm,
                                gpu_rpm: f.gpu_rpm,
                                cpu_pwm: cur_cpu_pwm,
                                gpu_pwm: cur_gpu_pwm,
                                cpu_load_pct: f.cpu_load_pct,
                                gpu_power_w: f.gpu_power_w,
                                cpu_t_fast: f.cpu_t_fast,
                                cpu_t_slow: f.cpu_t_slow,
                                cpu_dt_per_s: f.cpu_dt_per_s,
                                cpu_burst_s: f.cpu_burst_s,
                                cpu_saturated: f.cpu_saturated,
                                reason: cmd.reason,
                            });
                        }
                    } else {
                        // Sync current PWM baseline during cooldown
                        cur_cpu_pwm = 30;
                        cur_gpu_pwm = 30;
                    }

                    let spent = tick.elapsed();
                    if spent < Duration::from_millis(500) {
                        thread::sleep(Duration::from_millis(500) - spent);
                    }
                }
            }));
        }

        Self {
            stop,
            recording,
            active_scenario,
            reset_signal,
            features,
            _command: command,
            trace,
            transitions,
            threads,
            _start_instant: start_instant,
        }
    }

    pub fn begin_scenario(&self, name: &str) {
        *self.active_scenario.write().unwrap() = name.to_string();
        self.reset_signal.store(true, Ordering::Release);
        // Wait briefly for telemetry thread to re-seed filters cleanly
        thread::sleep(Duration::from_millis(220));
        self.recording.store(true, Ordering::Release);
    }

    pub fn end_scenario(&self) {
        self.recording.store(false, Ordering::Release);
    }

    pub fn snapshot_trace(&self) -> Vec<DynamicSampleRow> {
        self.trace.lock().unwrap().clone()
    }

    pub fn snapshot_transitions(&self) -> Vec<TransitionEvent> {
        self.transitions.lock().unwrap().clone()
    }

    pub fn latest_features(&self) -> ThermalFeatures {
        self.features.read().unwrap().clone()
    }

    pub fn stop(mut self) {
        self.recording.store(false, Ordering::Release);
        self.stop.store(true, Ordering::Release);
        for h in self.threads.drain(..) {
            let _ = h.join();
        }
    }
}

impl Drop for DynamicThermalScheduler {
    fn drop(&mut self) {
        self.recording.store(false, Ordering::Release);
        self.stop.store(true, Ordering::Release);
        for h in self.threads.drain(..) {
            let _ = h.join();
        }
    }
}
