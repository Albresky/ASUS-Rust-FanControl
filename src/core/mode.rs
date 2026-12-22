use serde::{Deserialize, Serialize};

/// Top-level mutually exclusive fan control authority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlMode {
    /// EC firmware controls fans via ATKACPI thermal profile (Silent / Balanced / Turbo).
    FirmwarePreset,
    /// Software overrides EC via AsusWinIO64 manual PWM test mode.
    ManualPwm,
    /// Software overrides EC via AsusWinIO64 using the custom temperature-to-PWM curve.
    FanCurve,
    /// Multi-threaded regime-routed dynamic thermal scheduler (decoupled CPU/GPU + saturation guard).
    DynamicSchedule,
}

impl ControlMode {
    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            ControlMode::FirmwarePreset => "固件自动 (EC)",
            ControlMode::ManualPwm => "手动 PWM",
            ControlMode::FanCurve => "温控曲线",
            ControlMode::DynamicSchedule => "动态调度",
        }
    }

    #[allow(dead_code)]
    pub fn short_tag(self) -> &'static str {
        match self {
            ControlMode::FirmwarePreset => "EC AUTO",
            ControlMode::ManualPwm => "MANUAL",
            ControlMode::FanCurve => "CURVE",
            ControlMode::DynamicSchedule => "DYNAMIC",
        }
    }
}

/// ASUS ATKACPI thermal profile IDs (DEVID_PERF_MODE = 0x00120075).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FirmwarePreset {
    Silent,
    Balanced,
    Turbo,
}

impl FirmwarePreset {
    pub fn acpi_id(self) -> u32 {
        match self {
            FirmwarePreset::Silent => 2,
            FirmwarePreset::Balanced => 0,
            FirmwarePreset::Turbo => 1,
        }
    }

    #[allow(dead_code)]
    pub fn from_acpi_id(id: u32) -> Self {
        match id {
            2 => FirmwarePreset::Silent,
            1 => FirmwarePreset::Turbo,
            _ => FirmwarePreset::Balanced,
        }
    }

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            FirmwarePreset::Silent => "静音",
            FirmwarePreset::Balanced => "性能",
            FirmwarePreset::Turbo => "增强",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            FirmwarePreset::Silent => "SILENT",
            FirmwarePreset::Balanced => "BALANCED",
            FirmwarePreset::Turbo => "TURBO",
        }
    }
}
