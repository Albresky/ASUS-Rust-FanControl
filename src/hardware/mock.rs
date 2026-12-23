use crate::core::mode::{ControlMode, FirmwarePreset};

pub struct MockHardware {
    tick: u64,
    cpu_temp: f64,
    gpu_temp: f64,
    cpu_rpm: f64,
    gpu_rpm: f64,
    manual_pwm: Option<(u8, u8)>,
    preset: FirmwarePreset,
}

impl MockHardware {
    pub fn new() -> Self {
        Self {
            tick: 0,
            cpu_temp: 58.0,
            gpu_temp: 52.0,
            cpu_rpm: 2400.0,
            gpu_rpm: 2200.0,
            manual_pwm: None,
            preset: FirmwarePreset::Balanced,
        }
    }

    pub fn set_preset(&mut self, preset: FirmwarePreset) {
        self.manual_pwm = None;
        self.preset = preset;
    }

    pub fn set_manual(&mut self, cpu_pct: u8, gpu_pct: u8) {
        self.manual_pwm = Some((cpu_pct, gpu_pct));
    }

    pub fn step(&mut self, mode: ControlMode) -> (Option<u32>, Option<u32>, Option<u8>, Option<u8>) {
        self.tick += 1;
        let t = self.tick as f64 * 0.25;

        // Realistic workload oscillation
        let load = 0.5 + 0.35 * (t * 0.35).sin() + 0.15 * (t * 1.1).cos();
        let (target_cpu_rpm, target_gpu_rpm) = match (mode, self.manual_pwm) {
            (
                ControlMode::ManualPwm | ControlMode::FanCurve | ControlMode::DynamicSchedule,
                Some((c, g)),
            ) => ((c as f64) * 58.0, (g as f64) * 56.0),
            _ => match self.preset {
                FirmwarePreset::Silent => (1800.0 + load * 900.0, 1600.0 + load * 800.0),
                FirmwarePreset::Balanced => (2600.0 + load * 1600.0, 2400.0 + load * 1500.0),
                FirmwarePreset::Turbo => (3800.0 + load * 1800.0, 3600.0 + load * 1700.0),
            },
        };

        // Smooth RPM inertia
        self.cpu_rpm += (target_cpu_rpm - self.cpu_rpm) * 0.25;
        self.gpu_rpm += (target_gpu_rpm - self.gpu_rpm) * 0.25;

        // Thermal response inversely proportional to fan RPM
        let cooling_cpu = (self.cpu_rpm / 5800.0) * 26.0;
        let cooling_gpu = (self.gpu_rpm / 5600.0) * 22.0;
        let target_cpu_t = (54.0 + load * 42.0 - cooling_cpu).clamp(38.0, 95.0);
        let target_gpu_t = (48.0 + load * 32.0 - cooling_gpu).clamp(36.0, 86.0);

        self.cpu_temp += (target_cpu_t - self.cpu_temp) * 0.22;
        self.gpu_temp += (target_gpu_t - self.gpu_temp) * 0.18;

        (
            Some(self.cpu_rpm.round() as u32),
            Some(self.gpu_rpm.round() as u32),
            Some(self.cpu_temp.round() as u8),
            Some(self.gpu_temp.round() as u8),
        )
    }

    /// Generates realistic 8-core mock temperatures & loads (including a drifting hotspot
    /// and one slightly warmer Core 2 to showcase Delta-T & Heatmap diagnostics).
    pub fn sample_cores(&self) -> (Vec<u8>, Vec<f32>) {
        let t = self.tick as f64 * 0.25;
        let pkg = self.cpu_temp;
        let hotspot = ((t * 0.18).floor() as usize) % 8;
        let mut temps = Vec::with_capacity(8);
        let mut loads = Vec::with_capacity(8);
        for c in 0..8 {
            let phase = (t * 0.55 + c as f64 * 0.9).sin() * 0.5 + 0.5;
            let boost = if c == hotspot { 1.0 } else { 0.0 };
            let paste_bias = if c == 2 { 5.0 } else { 0.0 };
            let load = ((18.0 + phase * 42.0 + boost * 38.0).clamp(4.0, 99.0)) as f32;
            let drop = (1.0 - (load as f64 / 100.0)) * 13.0;
            let ct = (pkg - drop + paste_bias).clamp(38.0, pkg.max(40.0)).round() as u8;
            temps.push(ct);
            loads.push(load);
        }
        (temps, loads)
    }
}
