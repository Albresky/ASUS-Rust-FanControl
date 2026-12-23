use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::core::curve::CurvePoint;
use crate::core::mode::FirmwarePreset;
use crate::core::scheduler::DynamicProfile;
use crate::i18n::Language;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TempSource {
    MaxCpuGpu,
    CpuOnly,
    GpuOnly,
}

impl TempSource {
    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            TempSource::MaxCpuGpu => "CPU / GPU 较高值",
            TempSource::CpuOnly => "仅 CPU 温度",
            TempSource::GpuOnly => "仅 GPU 温度",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AcquisitionConfig {
    pub polling_interval_ms: u64,
    pub history_seconds: u32,
    pub prefer_nvml_gpu_temp: bool,
}

impl Default for AcquisitionConfig {
    fn default() -> Self {
        Self {
            polling_interval_ms: 500,
            history_seconds: 120,
            prefer_nvml_gpu_temp: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ChartConfig {
    pub line_width: f32,
    pub show_area_fill: bool,
    pub show_grid: bool,
    pub show_crosshair: bool,
    pub y_axis_auto: bool,
    pub y_min_temp: f32,
    pub y_max_temp: f32,
}

impl Default for ChartConfig {
    fn default() -> Self {
        Self {
            line_width: 1.25,
            show_area_fill: false,
            show_grid: true,
            show_crosshair: true,
            y_axis_auto: false,
            y_min_temp: 30.0,
            y_max_temp: 105.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CurveConfig {
    /// false = Scheme 1 (CPU+GPU linked unified curve), true = Scheme 2 (CPU & GPU independent curves)
    pub separate_cpu_gpu: bool,
    pub temp_source: TempSource,
    pub smooth_window: usize,
    pub hysteresis_down_c: f64,
    pub max_step_up_pct: f64,
    pub max_step_down_pct: f64,
    pub write_deadband_pct: i32,
    pub min_pwm_pct: u8,
    pub max_pwm_pct: u8,
    /// Scheme 1: Unified linked curve points
    pub points: Vec<CurvePoint>,
    /// Scheme 2: Independent CPU fan curve points
    pub cpu_points: Vec<CurvePoint>,
    /// Scheme 2: Independent GPU fan curve points
    pub gpu_points: Vec<CurvePoint>,
}

impl Default for CurveConfig {
    fn default() -> Self {
        Self {
            separate_cpu_gpu: false,
            temp_source: TempSource::MaxCpuGpu,
            smooth_window: 6,
            hysteresis_down_c: 3.0,
            max_step_up_pct: 8.0,
            max_step_down_pct: 3.0,
            write_deadband_pct: 2,
            min_pwm_pct: 20,
            max_pwm_pct: 100,
            points: CurvePoint::preset_balanced(),
            cpu_points: CurvePoint::preset_balanced(),
            gpu_points: CurvePoint::preset_balanced(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SafetyConfig {
    pub failsafe_enabled: bool,
    pub failsafe_temp_c: u8,
    pub restore_auto_on_exit: bool,
}

impl Default for SafetyConfig {
    fn default() -> Self {
        Self {
            failsafe_enabled: true,
            failsafe_temp_c: 96,
            restore_auto_on_exit: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HardwareConfig {
    /// FX506HM physical wiring: fan index 1 = CPU fan, fan index 0 = GPU fan
    pub cpu_fan_index: u8,
    pub gpu_fan_index: u8,
    pub auto_elevate_system: bool,
    pub auto_start: bool,
    pub link_manual_sliders: bool,
    pub manual_cpu_pct: u8,
    pub manual_gpu_pct: u8,
    pub default_preset: FirmwarePreset,
    pub dynamic_profile: DynamicProfile,
    pub check_updates_on_startup: bool,
    pub auto_update_enabled: bool,
}

impl Default for HardwareConfig {
    fn default() -> Self {
        Self {
            cpu_fan_index: 1,
            gpu_fan_index: 0,
            auto_elevate_system: true,
            auto_start: false,
            link_manual_sliders: true,
            manual_cpu_pct: 60,
            manual_gpu_pct: 60,
            default_preset: FirmwarePreset::Balanced,
            dynamic_profile: DynamicProfile::Balanced,
            check_updates_on_startup: true,
            auto_update_enabled: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloseAction {
    Ask,
    Minimize,
    Exit,
}

impl Default for CloseAction {
    fn default() -> Self {
        Self::Ask
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

impl Default for ThemeMode {
    fn default() -> Self {
        Self::System
    }
}

impl ThemeMode {
    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::System => "跟随系统",
            ThemeMode::Light => "浅色",
            ThemeMode::Dark => "深色",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    pub language: Language,
    pub theme: ThemeMode,
    pub close_action: CloseAction,
    pub compact_mode: bool,
    pub show_rpm_bars: bool,
    pub max_rpm_scale: u32,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            language: Language::ZhCn,
            theme: ThemeMode::System,
            close_action: CloseAction::Ask,
            compact_mode: false,
            show_rpm_bars: true,
            max_rpm_scale: 6200,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AppConfig {
    pub acquisition: AcquisitionConfig,
    pub chart: ChartConfig,
    pub curve: CurveConfig,
    pub safety: SafetyConfig,
    pub hardware: HardwareConfig,
    pub ui: UiConfig,
}

impl AppConfig {
    pub fn default_config_path() -> PathBuf {
        let base = std::env::var_os("ProgramData")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
        base.join("TufFanControl").join("config.toml")
    }

    pub fn load_or_default(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(content) => match toml::from_str::<AppConfig>(&content) {
                Ok(mut cfg) => {
                    cfg.sanitize();
                    cfg
                }
                Err(_) => Self::default(),
            },
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("无法创建配置目录: {e}"))?;
        }
        let mut sanitized = self.clone();
        sanitized.sanitize();
        let text = toml::to_string_pretty(&sanitized).map_err(|e| format!("序列化失败: {e}"))?;
        fs::write(path, text).map_err(|e| format!("写入配置失败: {e}"))
    }

    pub fn sanitize(&mut self) {
        self.acquisition.polling_interval_ms = self.acquisition.polling_interval_ms.clamp(200, 2000);
        self.acquisition.history_seconds = self.acquisition.history_seconds.clamp(30, 600);

        self.chart.line_width = self.chart.line_width.clamp(0.8, 3.0);
        self.chart.y_min_temp = self.chart.y_min_temp.clamp(0.0, 80.0);
        self.chart.y_max_temp = self.chart.y_max_temp.clamp(self.chart.y_min_temp + 20.0, 120.0);

        self.curve.smooth_window = self.curve.smooth_window.clamp(1, 20);
        self.curve.hysteresis_down_c = self.curve.hysteresis_down_c.clamp(0.0, 10.0);
        self.curve.max_step_up_pct = self.curve.max_step_up_pct.clamp(1.0, 30.0);
        self.curve.max_step_down_pct = self.curve.max_step_down_pct.clamp(1.0, 30.0);
        self.curve.write_deadband_pct = self.curve.write_deadband_pct.clamp(1, 10);
        self.curve.min_pwm_pct = self.curve.min_pwm_pct.clamp(0, 60);
        self.curve.max_pwm_pct = self.curve.max_pwm_pct.clamp(self.curve.min_pwm_pct.max(40), 100);

        let min_p = self.curve.min_pwm_pct;
        let max_p = self.curve.max_pwm_pct;
        for list in [
            &mut self.curve.points,
            &mut self.curve.cpu_points,
            &mut self.curve.gpu_points,
        ] {
            if list.len() < 2 {
                *list = CurvePoint::preset_balanced();
            }
            list.sort_by_key(|p| p.temp);
            for p in list.iter_mut() {
                p.temp = p.temp.clamp(30, 100);
                p.pwm = p.pwm.clamp(min_p, max_p);
            }
        }

        self.safety.failsafe_temp_c = self.safety.failsafe_temp_c.clamp(85, 105);
        self.hardware.manual_cpu_pct = self.hardware.manual_cpu_pct.min(100);
        self.hardware.manual_gpu_pct = self.hardware.manual_gpu_pct.min(100);
        self.ui.max_rpm_scale = self.ui.max_rpm_scale.clamp(3000, 10000);
    }

    pub fn history_capacity(&self) -> usize {
        let interval = self.acquisition.polling_interval_ms.max(200) as usize;
        let total_ms = (self.acquisition.history_seconds as usize) * 1000;
        (total_ms / interval).clamp(30, 3000)
    }
}
