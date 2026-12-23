use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::config::{AppConfig, TempSource};
use crate::core::curve::FanCurveEngine;
use crate::core::mode::{ControlMode, FirmwarePreset};
use crate::core::optimizer::{FanHardwareProfile, SmartProfile};
use crate::core::scheduler::{DynamicProfile, DynamicSchedulerWorker, RegimeNode, SensorInput};
use crate::core::telemetry::{HistoryPoint, TelemetryRingBuffer, TelemetrySnapshot};
use crate::hardware::asus_winio::AsusWinIoClient;
use crate::hardware::atk_acpi::{AtkAcpiClient, DEVID_PERF_MODE};
use crate::hardware::mock::MockHardware;
use crate::hardware::nvml::NvmlClient;
use crate::hardware::resources::{
    clean_gpu_name, is_system_account, read_cpu_model_name, CpuLoadSampler,
    PerCoreThermalEstimator,
};

use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const WM_APP_TELEMETRY: u32 = 0x8000 + 1;

#[derive(Debug, Clone)]
enum PendingCmd {
    None,
    SetPreset(FirmwarePreset),
    SetManual { cpu_pct: u8, gpu_pct: u8 },
    SetCurve,
    SetDynamic(DynamicProfile),
    StartCalibration,
    CancelCalibration,
    ResetThermalLearning,
}

struct CommandSlot {
    cmd: PendingCmd,
    updated_config: Option<AppConfig>,
    force_curve_write: bool,
    stop: bool,
    notify_hwnd: usize,
}

pub struct SharedState {
    pub snapshot: TelemetrySnapshot,
    pub history: TelemetryRingBuffer,
    pub logs: VecDeque<String>,
    pub smart_profile: SmartProfile,
}

impl SharedState {
    fn push_log(&mut self, msg: impl Into<String>) {
        let elapsed = self.snapshot.timestamp_sec;
        let line = format!("[{:07.1}s] {}", elapsed, msg.into());
        if self.logs.len() >= 200 {
            self.logs.pop_front();
        }
        self.logs.push_back(line);
    }
}

pub struct HardwareWorker {
    slot: Arc<(Mutex<CommandSlot>, Condvar)>,
    pub shared: Arc<Mutex<SharedState>>,
    handle: Option<JoinHandle<()>>,
}

impl HardwareWorker {
    pub fn start(initial_cfg: AppConfig, mock_mode: bool) -> Self {
        let history_cap = initial_cfg.history_capacity();
        let mut init_snap = TelemetrySnapshot::default();
        init_snap.active_preset = initial_cfg.hardware.default_preset;
        init_snap.dynamic_profile = initial_cfg.hardware.dynamic_profile;
        init_snap.manual_cpu_pct = initial_cfg.hardware.manual_cpu_pct;
        init_snap.manual_gpu_pct = initial_cfg.hardware.manual_gpu_pct;
        init_snap.mock_mode = mock_mode;
        init_snap.is_system = is_system_account();

        let profile_path = SmartProfile::default_path();
        let initial_profile = SmartProfile::load_or_default(&profile_path);

        let shared = Arc::new(Mutex::new(SharedState {
            snapshot: init_snap,
            history: TelemetryRingBuffer::new(history_cap),
            logs: VecDeque::with_capacity(200),
            smart_profile: initial_profile,
        }));

        let slot = Arc::new((
            Mutex::new(CommandSlot {
                cmd: PendingCmd::None,
                updated_config: None,
                force_curve_write: false,
                stop: false,
                notify_hwnd: 0,
            }),
            Condvar::new(),
        ));

        let slot_bg = Arc::clone(&slot);
        let shared_bg = Arc::clone(&shared);

        let handle = thread::Builder::new()
            .name("tuf-hw-worker".into())
            .spawn(move || run_loop(initial_cfg, mock_mode, slot_bg, shared_bg))
            .expect("Failed to spawn hardware worker thread");

        Self {
            slot,
            shared,
            handle: Some(handle),
        }
    }

    pub fn attach_hwnd(&self, hwnd: usize) {
        let (lock, _) = &*self.slot;
        if let Ok(mut guard) = lock.lock() {
            guard.notify_hwnd = hwnd;
        }
    }

    pub fn post_preset(&self, preset: FirmwarePreset) {
        let (lock, cvar) = &*self.slot;
        if let Ok(mut guard) = lock.lock() {
            guard.cmd = PendingCmd::SetPreset(preset);
            cvar.notify_one();
        }
    }

    pub fn post_manual(&self, cpu_pct: u8, gpu_pct: u8) {
        let (lock, cvar) = &*self.slot;
        if let Ok(mut guard) = lock.lock() {
            guard.cmd = PendingCmd::SetManual { cpu_pct, gpu_pct };
            cvar.notify_one();
        }
    }

    pub fn post_curve_mode(&self) {
        let (lock, cvar) = &*self.slot;
        if let Ok(mut guard) = lock.lock() {
            guard.cmd = PendingCmd::SetCurve;
            guard.force_curve_write = true;
            cvar.notify_one();
        }
    }

    pub fn post_dynamic_mode(&self, profile: DynamicProfile) {
        let (lock, cvar) = &*self.slot;
        if let Ok(mut guard) = lock.lock() {
            guard.cmd = PendingCmd::SetDynamic(profile);
            cvar.notify_one();
        }
    }

    pub fn post_start_calibration(&self) {
        let (lock, cvar) = &*self.slot;
        if let Ok(mut guard) = lock.lock() {
            guard.cmd = PendingCmd::StartCalibration;
            cvar.notify_one();
        }
    }

    pub fn post_cancel_calibration(&self) {
        let (lock, cvar) = &*self.slot;
        if let Ok(mut guard) = lock.lock() {
            guard.cmd = PendingCmd::CancelCalibration;
            cvar.notify_one();
        }
    }

    pub fn post_reset_thermal_learning(&self) {
        let (lock, cvar) = &*self.slot;
        if let Ok(mut guard) = lock.lock() {
            guard.cmd = PendingCmd::ResetThermalLearning;
            cvar.notify_one();
        }
    }

    pub fn post_config(&self, cfg: AppConfig, force_curve: bool) {
        let (lock, cvar) = &*self.slot;
        if let Ok(mut guard) = lock.lock() {
            guard.updated_config = Some(cfg);
            if force_curve {
                guard.force_curve_write = true;
            }
            cvar.notify_one();
        }
    }

    pub fn clear_history(&self) {
        if let Ok(mut st) = self.shared.lock() {
            st.history.clear();
            st.push_log("已清空温度历史缓冲");
        }
    }

    pub fn push_log(&self, msg: impl Into<String>) {
        if let Ok(mut st) = self.shared.lock() {
            st.push_log(msg);
        }
    }
}

impl Drop for HardwareWorker {
    fn drop(&mut self) {
        {
            let (lock, cvar) = &*self.slot;
            if let Ok(mut guard) = lock.lock() {
                guard.stop = true;
                cvar.notify_one();
            }
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn run_loop(
    mut cfg: AppConfig,
    mock_mode: bool,
    slot: Arc<(Mutex<CommandSlot>, Condvar)>,
    shared: Arc<Mutex<SharedState>>,
) {
    let started = Instant::now();
    let is_sys = is_system_account();

    let atk = if mock_mode {
        None
    } else {
        Some(AtkAcpiClient::open())
    };
    let mut winio = if mock_mode {
        None
    } else {
        Some(AsusWinIoClient::open(cfg.safety.restore_auto_on_exit))
    };
    let nvml = if mock_mode {
        None
    } else {
        Some(NvmlClient::open())
    };
    let mut mock = if mock_mode {
        Some(MockHardware::new())
    } else {
        None
    };

    let winio_ready = mock_mode || winio.as_ref().is_some_and(|w| w.ready());
    let atk_available = mock_mode || atk.as_ref().is_some_and(|a| a.available());
    let nvml_ready = mock_mode || nvml.as_ref().is_some_and(|n| n.ready());

    let cpu_model = read_cpu_model_name().unwrap_or_else(|| "Intel Core i7-11800H".into());
    let gpu_model = if mock_mode {
        "RTX 3060 Laptop GPU".to_string()
    } else {
        nvml.as_ref()
            .and_then(|n| n.read_gpu_name())
            .map(|s| clean_gpu_name(&s))
            .unwrap_or_default()
    };

    {
        if let Ok(mut st) = shared.lock() {
            if mock_mode {
                st.push_log("启动模式: MOCK 仿真模式 (未访问真实 EC/ACPI)");
            } else {
                st.push_log(format!(
                    "硬件初始化完成: SYSTEM={} | WinIO={} | ATKACPI={} | NVML={}",
                    is_sys, winio_ready, atk_available, nvml_ready
                ));
            }
        }
    }

    let make_curve_cfg = |base: &crate::config::CurveConfig, for_gpu: bool| {
        let mut c = base.clone();
        if base.separate_cpu_gpu {
            c.points = if for_gpu {
                base.gpu_points.clone()
            } else {
                base.cpu_points.clone()
            };
        }
        c
    };

    let mut cpu_curve_engine = FanCurveEngine::new(make_curve_cfg(&cfg.curve, false), cfg.safety.clone());
    let mut gpu_curve_engine = FanCurveEngine::new(make_curve_cfg(&cfg.curve, true), cfg.safety.clone());
    let dyn_scheduler = DynamicSchedulerWorker::start();
    let mut active_mode = ControlMode::FirmwarePreset;
    let mut active_preset = cfg.hardware.default_preset;
    let mut dynamic_profile = cfg.hardware.dynamic_profile;
    let mut last_dyn_written: Option<(u8, u8)> = None;
    let mut manual_cpu = cfg.hardware.manual_cpu_pct;
    let mut manual_gpu = cfg.hardware.manual_gpu_pct;

    let mut cpu_load_sampler = CpuLoadSampler::new();
    let mut per_core_estimator = PerCoreThermalEstimator::new();
    let profile_path = SmartProfile::default_path();
    let mut smart_profile = shared.lock().unwrap().smart_profile.clone();
    let mut samples_since_save = 0u32;

    // Phase 1 active fan calibration state
    const SWEEP_STEPS: [u8; 11] = [0, 15, 25, 35, 45, 55, 65, 75, 85, 95, 100];
    let mut calib_active = false;
    let mut calib_idx: usize = 0;
    let mut calib_step_started = Instant::now();
    let mut calib_samples: Vec<(u8, u32, u32)> = Vec::new();
    let mut calib_prev_mode = ControlMode::FirmwarePreset;
    let calib_settle = Duration::from_millis(if mock_mode { 550 } else { 2400 });

    loop {
        // 1. Drain pending commands & config updates
        let (cmd, new_cfg, mut force_curve, stop, notify_hwnd) = {
            let (lock, _) = &*slot;
            let mut guard = lock.lock().unwrap();
            let c = std::mem::replace(&mut guard.cmd, PendingCmd::None);
            let nc = guard.updated_config.take();
            let fc = guard.force_curve_write;
            guard.force_curve_write = false;
            (c, nc, fc, guard.stop, guard.notify_hwnd)
        };

        if stop {
            break;
        }

        if let Some(updated) = new_cfg {
            let new_cap = updated.history_capacity();
            cfg = updated;
            if let Some(w) = winio.as_mut() {
                w.restore_auto_on_exit = cfg.safety.restore_auto_on_exit;
            }
            cpu_curve_engine.update_config(make_curve_cfg(&cfg.curve, false), cfg.safety.clone());
            gpu_curve_engine.update_config(make_curve_cfg(&cfg.curve, true), cfg.safety.clone());
            if let Ok(mut st) = shared.lock() {
                st.history.set_capacity(new_cap);
            }
        }

        let mut last_error: Option<String> = None;

        match cmd {
            PendingCmd::None => {}
            PendingCmd::SetPreset(preset) => {
                if let Some(m) = mock.as_mut() {
                    m.set_preset(preset);
                    active_mode = ControlMode::FirmwarePreset;
                    active_preset = preset;
                } else {
                    if let Some(w) = winio.as_mut() {
                        if w.ready() {
                            w.set_auto();
                            thread::sleep(Duration::from_millis(40));
                        }
                    }
                    if let Some(a) = atk.as_ref() {
                        if a.available() {
                            if !a.devs(DEVID_PERF_MODE, preset.acpi_id()) {
                                last_error = Some("ATKACPI 写入性能档位失败".into());
                            }
                        }
                    }
                    active_mode = ControlMode::FirmwarePreset;
                    active_preset = preset;
                }
                if let Ok(mut st) = shared.lock() {
                    st.push_log(format!("切换模式 -> 固件自动 [{}]", preset.code()));
                }
            }
            PendingCmd::SetManual { cpu_pct, gpu_pct } => {
                manual_cpu = cpu_pct.min(100);
                manual_gpu = gpu_pct.min(100);
                if let Some(m) = mock.as_mut() {
                    m.set_manual(manual_cpu, manual_gpu);
                    active_mode = ControlMode::ManualPwm;
                } else if let Some(w) = winio.as_mut() {
                    if w.ready() {
                        w.set_manual_percent(
                            cfg.hardware.cpu_fan_index,
                            cfg.hardware.gpu_fan_index,
                            manual_cpu,
                            manual_gpu,
                        );
                        active_mode = ControlMode::ManualPwm;
                    } else {
                        last_error = Some("WinIO 未就绪 (需 SYSTEM 权限)".into());
                    }
                }
                if let Ok(mut st) = shared.lock() {
                    st.push_log(format!(
                        "切换模式 -> 手动 PWM (CPU: {}% / GPU: {}%)",
                        manual_cpu, manual_gpu
                    ));
                }
            }
            PendingCmd::SetCurve => {
                if winio_ready {
                    cpu_curve_engine.reset_state();
                    gpu_curve_engine.reset_state();
                    active_mode = ControlMode::FanCurve;
                    force_curve = true;
                    if let Ok(mut st) = shared.lock() {
                        st.push_log("切换模式 -> 自定义温控曲线");
                    }
                } else {
                    last_error = Some("WinIO 未就绪，无法启用温控曲线".into());
                }
            }
            PendingCmd::SetDynamic(prof) => {
                if winio_ready {
                    let switching = active_mode != ControlMode::DynamicSchedule;
                    dynamic_profile = prof;
                    active_mode = ControlMode::DynamicSchedule;
                    if switching {
                        dyn_scheduler.reset();
                    }
                    last_dyn_written = None;
                    if let Ok(mut st) = shared.lock() {
                        st.push_log(format!("切换模式 -> 动态调度 [{}]", prof.code()));
                    }
                } else {
                    last_error = Some("WinIO 未就绪，无法启用动态调度".into());
                }
            }
            PendingCmd::StartCalibration => {
                if winio_ready {
                    calib_active = true;
                    calib_idx = 0;
                    calib_samples.clear();
                    calib_prev_mode = active_mode;
                    calib_step_started = Instant::now();
                    let p0 = SWEEP_STEPS[0];
                    if let Some(m) = mock.as_mut() {
                        m.set_manual(p0, p0);
                    } else if let Some(w) = winio.as_mut() {
                        w.set_manual_percent(cfg.hardware.cpu_fan_index, cfg.hardware.gpu_fan_index, p0, p0);
                    }
                    if let Ok(mut st) = shared.lock() {
                        st.push_log("开始风扇硬件扫频标定 (0% -> 100%)");
                    }
                } else {
                    last_error = Some("WinIO 未就绪，无法执行风扇标定".into());
                }
            }
            PendingCmd::CancelCalibration => {
                if calib_active {
                    calib_active = false;
                    active_mode = calib_prev_mode;
                    if active_mode == ControlMode::FirmwarePreset {
                        if let Some(m) = mock.as_mut() {
                            m.set_preset(active_preset);
                        } else if let Some(w) = winio.as_mut() {
                            w.set_auto();
                        }
                    } else if active_mode == ControlMode::ManualPwm {
                        if let Some(m) = mock.as_mut() {
                            m.set_manual(manual_cpu, manual_gpu);
                        } else if let Some(w) = winio.as_mut() {
                            w.set_manual_percent(
                                cfg.hardware.cpu_fan_index,
                                cfg.hardware.gpu_fan_index,
                                manual_cpu,
                                manual_gpu,
                            );
                        }
                    }
                    if let Ok(mut st) = shared.lock() {
                        st.push_log("已中止风扇硬件标定并恢复原模式");
                    }
                }
            }
            PendingCmd::ResetThermalLearning => {
                smart_profile.thermal = Default::default();
                let _ = smart_profile.save(&profile_path);
                if let Ok(mut st) = shared.lock() {
                    st.smart_profile = smart_profile.clone();
                    st.push_log("已重置日常热学学习画像");
                }
            }
        }

        // 2. Poll sensors
        let (mut cpu_rpm, mut gpu_rpm, mut cpu_temp, mut gpu_temp) = if let Some(m) = mock.as_mut()
        {
            m.step(active_mode)
        } else {
            let (mut cr, mut gr, ct, mut gt) = winio
                .as_ref()
                .map(|w| w.read_status(cfg.hardware.cpu_fan_index, cfg.hardware.gpu_fan_index))
                .unwrap_or((None, None, None, None));

            if let Some(a) = atk.as_ref() {
                if a.available() {
                    let (ac, ag, _mode) = a.read_status();
                    if cr.is_none() {
                        cr = ac;
                    }
                    if gr.is_none() {
                        gr = ag;
                    }
                }
            }

            if cfg.acquisition.prefer_nvml_gpu_temp {
                if let Some(n) = nvml.as_ref() {
                    if let Some(nt) = n.read_gpu_temp() {
                        gt = Some(nt);
                    }
                }
            }
            (cr, gr, ct, gt)
        };

        let cpu_load_now = cpu_load_sampler.sample_pct();
        let gpu_pwr_now = if mock_mode {
            gpu_temp.map(|t| (t as f32 - 35.0).max(5.0) * 1.4)
        } else {
            nvml.as_ref().and_then(|n| n.read_gpu_power_w())
        };

        // Always feed the background dynamic router thread so state & features stay warm
        if let (Some(ct), Some(gt)) = (cpu_temp, gpu_temp) {
            dyn_scheduler.feed(SensorInput {
                valid: true,
                cpu_temp: ct,
                gpu_temp: gt,
                cpu_load_pct: cpu_load_now.unwrap_or(0.0),
                gpu_power_w: gpu_pwr_now.unwrap_or(15.0),
                failsafe_temp_c: if cfg.safety.failsafe_enabled {
                    cfg.safety.failsafe_temp_c
                } else {
                    100
                },
                min_pwm_pct: cfg.curve.min_pwm_pct,
                max_pwm_pct: cfg.curve.max_pwm_pct,
                profile: dynamic_profile,
            });
        }

        // 2b. Phase 1 Active Calibration step progression (with thermal safety guard)
        let mut calib_progress = 0.0_f32;
        let mut calib_step_pwm = 0u8;
        if calib_active {
            let overheated = cpu_temp.is_some_and(|t| t >= cfg.safety.failsafe_temp_c.min(94))
                || gpu_temp.is_some_and(|t| t >= 90);
            if overheated {
                calib_active = false;
                active_mode = calib_prev_mode;
                if let Some(m) = mock.as_mut() {
                    m.set_manual(100, 100);
                } else if let Some(w) = winio.as_mut() {
                    w.set_auto();
                }
                last_error = Some("温度过高，已自动安全中止标定".into());
                if let Ok(mut st) = shared.lock() {
                    st.push_log("安全熔断: 标定期间温度过高，已中止并恢复风扇控制");
                }
            } else {
                calib_step_pwm = SWEEP_STEPS[calib_idx];
                calib_progress = (calib_idx as f32) / (SWEEP_STEPS.len() as f32);
                if calib_step_started.elapsed() >= calib_settle {
                    let cr = cpu_rpm.unwrap_or(0);
                    let gr = gpu_rpm.unwrap_or(0);
                    calib_samples.push((calib_step_pwm, cr, gr));
                    calib_idx += 1;
                    if calib_idx >= SWEEP_STEPS.len() {
                        calib_active = false;
                        calib_progress = 1.0;
                        smart_profile.hardware = FanHardwareProfile::from_sweep(calib_samples.clone());
                        let _ = smart_profile.save(&profile_path);
                        // Restore previous mode cleanly
                        active_mode = calib_prev_mode;
                        if active_mode == ControlMode::FirmwarePreset {
                            if let Some(m) = mock.as_mut() {
                                m.set_preset(active_preset);
                            } else if let Some(w) = winio.as_mut() {
                                w.set_auto();
                            }
                        } else if active_mode == ControlMode::ManualPwm {
                            if let Some(m) = mock.as_mut() {
                                m.set_manual(manual_cpu, manual_gpu);
                            } else if let Some(w) = winio.as_mut() {
                                w.set_manual_percent(
                                    cfg.hardware.cpu_fan_index,
                                    cfg.hardware.gpu_fan_index,
                                    manual_cpu,
                                    manual_gpu,
                                );
                            }
                        } else {
                            force_curve = true;
                        }
                        if let Ok(mut st) = shared.lock() {
                            st.smart_profile = smart_profile.clone();
                            st.push_log(format!(
                                "风扇标定完成: 起转 {}%/{}% | 峰值 {}/{} RPM | 效率拐点 {}%",
                                smart_profile.hardware.cpu_spinup_pwm,
                                smart_profile.hardware.gpu_spinup_pwm,
                                smart_profile.hardware.cpu_max_rpm,
                                smart_profile.hardware.gpu_max_rpm,
                                smart_profile.hardware.efficiency_knee_pwm
                            ));
                        }
                    } else {
                        let next_p = SWEEP_STEPS[calib_idx];
                        calib_step_pwm = next_p;
                        calib_step_started = Instant::now();
                        if let Some(m) = mock.as_mut() {
                            m.set_manual(next_p, next_p);
                        } else if let Some(w) = winio.as_mut() {
                            w.set_manual_percent(
                                cfg.hardware.cpu_fan_index,
                                cfg.hardware.gpu_fan_index,
                                next_p,
                                next_p,
                            );
                        }
                    }
                }
            }
        } else {
            // Phase 2 Passive Online Thermal Learning
            smart_profile
                .thermal
                .observe(cpu_temp, gpu_temp, cpu_load_now, gpu_pwr_now);
            samples_since_save += 1;
            if samples_since_save >= 120 {
                samples_since_save = 0;
                let _ = smart_profile.save(&profile_path);
            }
        }

        // 3. Evaluate fan curve or dynamic scheduler if active
        let mut curve_pwm: Option<u8> = None;
        let mut curve_smooth: Option<f64> = None;
        let mut curve_gpu_pwm: Option<u8> = None;
        let mut curve_gpu_smooth: Option<f64> = None;
        let mut dyn_node = RegimeNode::IdleSilent;
        let mut dyn_cpu_pwm: Option<u8> = None;
        let mut dyn_gpu_pwm: Option<u8> = None;
        let mut dyn_saturated = false;
        let mut failsafe_active = false;

        if !calib_active && active_mode == ControlMode::DynamicSchedule && winio_ready {
            let dyn_out = dyn_scheduler.latest();
            dyn_node = dyn_out.active_node;
            dyn_cpu_pwm = Some(dyn_out.cpu_pwm);
            dyn_gpu_pwm = Some(dyn_out.gpu_pwm);
            dyn_saturated = dyn_out.cpu_saturated;
            failsafe_active = dyn_out.failsafe_active;

            if let Some(log_msg) = dyn_out.last_transition_log {
                if let Ok(mut st) = shared.lock() {
                    st.push_log(log_msg);
                }
            }

            let target_pair = (dyn_out.cpu_pwm, dyn_out.gpu_pwm);
            if last_dyn_written != Some(target_pair) || failsafe_active {
                if let Some(m) = mock.as_mut() {
                    m.set_manual(target_pair.0, target_pair.1);
                } else if let Some(w) = winio.as_mut() {
                    w.set_manual_percent(
                        cfg.hardware.cpu_fan_index,
                        cfg.hardware.gpu_fan_index,
                        target_pair.0,
                        target_pair.1,
                    );
                }
                last_dyn_written = Some(target_pair);
            }
        }

        if !calib_active && active_mode == ControlMode::FanCurve && winio_ready {
            if cfg.curve.separate_cpu_gpu {
                let cpu_write = cpu_temp.and_then(|t| cpu_curve_engine.step(t as f64, force_curve));
                let gpu_write = gpu_temp.and_then(|t| gpu_curve_engine.step(t as f64, force_curve));
                curve_smooth = cpu_curve_engine.last_smoothed_temp;
                curve_pwm = cpu_curve_engine.last_target_pwm;
                curve_gpu_smooth = gpu_curve_engine.last_smoothed_temp;
                curve_gpu_pwm = gpu_curve_engine.last_target_pwm;
                failsafe_active =
                    cpu_curve_engine.failsafe_triggered || gpu_curve_engine.failsafe_triggered;

                if cpu_write.is_some() || gpu_write.is_some() {
                    let out_c = cpu_write.or(curve_pwm).unwrap_or(50);
                    let out_g = gpu_write.or(curve_gpu_pwm).unwrap_or(out_c);
                    if let Some(m) = mock.as_mut() {
                        m.set_manual(out_c, out_g);
                    } else if let Some(w) = winio.as_mut() {
                        w.set_manual_percent(
                            cfg.hardware.cpu_fan_index,
                            cfg.hardware.gpu_fan_index,
                            out_c,
                            out_g,
                        );
                    }
                }
            } else {
                let ref_temp = match cfg.curve.temp_source {
                    TempSource::MaxCpuGpu => match (cpu_temp, gpu_temp) {
                        (Some(c), Some(g)) => Some(c.max(g)),
                        (Some(c), None) => Some(c),
                        (None, Some(g)) => Some(g),
                        (None, None) => None,
                    },
                    TempSource::CpuOnly => cpu_temp,
                    TempSource::GpuOnly => gpu_temp,
                };

                if let Some(rt) = ref_temp {
                    let write_pwm = cpu_curve_engine.step(rt as f64, force_curve);
                    curve_smooth = cpu_curve_engine.last_smoothed_temp;
                    curve_pwm = cpu_curve_engine.last_target_pwm;
                    curve_gpu_smooth = curve_smooth;
                    curve_gpu_pwm = curve_pwm;
                    failsafe_active = cpu_curve_engine.failsafe_triggered;

                    if let Some(pwm) = write_pwm {
                        if let Some(m) = mock.as_mut() {
                            m.set_manual(pwm, pwm);
                        } else if let Some(w) = winio.as_mut() {
                            w.set_manual_percent(
                                cfg.hardware.cpu_fan_index,
                                cfg.hardware.gpu_fan_index,
                                pwm,
                                pwm,
                            );
                        }
                    }
                }
            }
        }

        // Clamp nonsensical RPM spikes
        if cpu_rpm.is_some_and(|v| v > 15000) {
            cpu_rpm = None;
        }
        if gpu_rpm.is_some_and(|v| v > 15000) {
            gpu_rpm = None;
        }
        if cpu_temp.is_some_and(|v| v > 125) {
            cpu_temp = None;
        }
        if gpu_temp.is_some_and(|v| v > 125) {
            gpu_temp = None;
        }

        let (core_temps, core_loads) = if let Some(m) = mock.as_ref() {
            m.sample_cores()
        } else {
            per_core_estimator.sample(cpu_temp)
        };

        let t_sec = started.elapsed().as_secs_f64();

        // 4. Publish snapshot & history
        if let Ok(mut st) = shared.lock() {
            st.snapshot = TelemetrySnapshot {
                timestamp_sec: t_sec,
                cpu_rpm,
                gpu_rpm,
                cpu_temp,
                gpu_temp,
                cpu_model: cpu_model.clone(),
                gpu_model: gpu_model.clone(),
                winio_ready,
                atk_available,
                nvml_ready,
                is_system: is_sys,
                mock_mode,
                active_mode,
                active_preset,
                manual_cpu_pct: manual_cpu,
                manual_gpu_pct: manual_gpu,
                curve_output_pwm: curve_pwm,
                curve_smooth_temp: curve_smooth,
                curve_gpu_output_pwm: curve_gpu_pwm,
                curve_gpu_smooth_temp: curve_gpu_smooth,
                dynamic_profile,
                dynamic_node: dyn_node,
                dynamic_cpu_pwm: dyn_cpu_pwm,
                dynamic_gpu_pwm: dyn_gpu_pwm,
                dynamic_saturated: dyn_saturated,
                dynamic_cpu_load_pct: cpu_load_now.unwrap_or(0.0),
                dynamic_gpu_power_w: gpu_pwr_now,
                core_temps: core_temps.clone(),
                core_loads,
                core_temp_estimated: true,
                failsafe_active,
                calibrating: calib_active,
                calib_progress,
                calib_step_pwm,
                last_error,
            };
            st.smart_profile = smart_profile.clone();
            st.history.push(HistoryPoint {
                t_sec,
                cpu_temp: cpu_temp.map(|v| v as f64),
                gpu_temp: gpu_temp.map(|v| v as f64),
                cpu_rpm: cpu_rpm.map(|v| v as f64),
                gpu_rpm: gpu_rpm.map(|v| v as f64),
                core_temps,
            });
        }

        if notify_hwnd != 0 {
            unsafe {
                PostMessageW(notify_hwnd as *mut _, WM_APP_TELEMETRY, 0, 0);
            }
        }

        // 5. Wait for polling interval or immediate command wake
        let wait_dur = Duration::from_millis(cfg.acquisition.polling_interval_ms.clamp(200, 2000));
        let (lock, cvar) = &*slot;
        let guard = lock.lock().unwrap();
        if matches!(guard.cmd, PendingCmd::None) && !guard.stop && guard.updated_config.is_none() {
            let _ = cvar.wait_timeout(guard, wait_dur).unwrap();
        }
    }
}
