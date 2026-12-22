use std::collections::VecDeque;

use crate::core::mode::{ControlMode, FirmwarePreset};
use crate::core::scheduler::{DynamicProfile, RegimeNode};

#[derive(Debug, Clone)]
pub struct TelemetrySnapshot {
    /// Elapsed seconds since worker start
    pub timestamp_sec: f64,
    pub cpu_rpm: Option<u32>,
    pub gpu_rpm: Option<u32>,
    pub cpu_temp: Option<u8>,
    pub gpu_temp: Option<u8>,
    pub cpu_model: String,
    pub gpu_model: String,
    pub winio_ready: bool,
    pub atk_available: bool,
    pub nvml_ready: bool,
    pub is_system: bool,
    pub mock_mode: bool,
    pub active_mode: ControlMode,
    pub active_preset: FirmwarePreset,
    pub manual_cpu_pct: u8,
    pub manual_gpu_pct: u8,
    pub curve_output_pwm: Option<u8>,
    pub curve_smooth_temp: Option<f64>,
    pub curve_gpu_output_pwm: Option<u8>,
    pub curve_gpu_smooth_temp: Option<f64>,
    pub dynamic_profile: DynamicProfile,
    pub dynamic_node: RegimeNode,
    pub dynamic_cpu_pwm: Option<u8>,
    pub dynamic_gpu_pwm: Option<u8>,
    pub dynamic_saturated: bool,
    pub dynamic_cpu_load_pct: f32,
    pub dynamic_gpu_power_w: Option<f32>,
    pub failsafe_active: bool,
    pub calibrating: bool,
    pub calib_progress: f32,
    pub calib_step_pwm: u8,
    pub last_error: Option<String>,
}

impl Default for TelemetrySnapshot {
    fn default() -> Self {
        Self {
            timestamp_sec: 0.0,
            cpu_rpm: None,
            gpu_rpm: None,
            cpu_temp: None,
            gpu_temp: None,
            cpu_model: String::new(),
            gpu_model: String::new(),
            winio_ready: false,
            atk_available: false,
            nvml_ready: false,
            is_system: false,
            mock_mode: false,
            active_mode: ControlMode::FirmwarePreset,
            active_preset: FirmwarePreset::Balanced,
            manual_cpu_pct: 60,
            manual_gpu_pct: 60,
            curve_output_pwm: None,
            curve_smooth_temp: None,
            curve_gpu_output_pwm: None,
            curve_gpu_smooth_temp: None,
            dynamic_profile: DynamicProfile::Balanced,
            dynamic_node: RegimeNode::IdleSilent,
            dynamic_cpu_pwm: None,
            dynamic_gpu_pwm: None,
            dynamic_saturated: false,
            dynamic_cpu_load_pct: 0.0,
            dynamic_gpu_power_w: None,
            failsafe_active: false,
            calibrating: false,
            calib_progress: 0.0,
            calib_step_pwm: 0,
            last_error: None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub struct HistoryPoint {
    pub t_sec: f64,
    pub cpu_temp: Option<f64>,
    pub gpu_temp: Option<f64>,
    pub cpu_rpm: Option<f64>,
    pub gpu_rpm: Option<f64>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct TempStats {
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub avg: Option<f64>,
}

pub struct TelemetryRingBuffer {
    buf: VecDeque<HistoryPoint>,
    capacity: usize,
}

impl TelemetryRingBuffer {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(30);
        Self {
            buf: VecDeque::with_capacity(cap),
            capacity: cap,
        }
    }

    pub fn set_capacity(&mut self, capacity: usize) {
        self.capacity = capacity.max(30);
        while self.buf.len() > self.capacity {
            self.buf.pop_front();
        }
    }

    pub fn push(&mut self, pt: HistoryPoint) {
        if self.buf.len() >= self.capacity {
            self.buf.pop_front();
        }
        self.buf.push_back(pt);
    }

    pub fn clear(&mut self) {
        self.buf.clear();
    }

    pub fn iter(&self) -> impl Iterator<Item = &HistoryPoint> {
        self.buf.iter()
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn stats(&self, cpu: bool) -> TempStats {
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        let mut sum = 0.0;
        let mut count = 0usize;

        for p in &self.buf {
            let val = if cpu { p.cpu_temp } else { p.gpu_temp };
            if let Some(v) = val {
                if v < min {
                    min = v;
                }
                if v > max {
                    max = v;
                }
                sum += v;
                count += 1;
            }
        }

        if count == 0 {
            TempStats::default()
        } else {
            TempStats {
                min: Some(min),
                max: Some(max),
                avg: Some(sum / count as f64),
            }
        }
    }
}
