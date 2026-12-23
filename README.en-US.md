<div align="center">
  <img src="assets/logo.svg" alt="ASUS TUF Fan Control Logo" width="112" height="112" />
  <h1>ASUS TUF Fan Control</h1>
  <p>Native Rust (Win32 / GDI+) fan controller and real-time thermal monitor for ASUS laptops</p>
  <p>
    <img src="https://img.shields.io/badge/Rust-1.100%2B-orange?logo=rust" alt="Rust" />
    <img src="https://img.shields.io/badge/Platform-Windows%20x64-0078D6?logo=windows" alt="Windows x64" />
    <img src="https://img.shields.io/badge/RAM-~4.5%20MB-22C55E" alt="RAM" />
    <img src="https://img.shields.io/badge/Version-v0.2.4-E58E1A" alt="Version" />
    <a href="https://github.com/Albresky"><img src="https://img.shields.io/badge/Author-Albresky-2D5BE3?logo=github" alt="Author Albresky" /></a>
  </p>
</div>

[简体中文](README.md) | **English**

---

## Download

- **Latest Release**: [GitHub Releases](https://github.com/Albresky/ASUS-Rust-FanControl/releases/latest)

---

## Features

<table width="100%">
  <tr>
    <td width="50%" align="center" valign="top">
      <img src="images/monitor.png" alt="Real-time Monitor and Dynamic Scheduler" width="100%" />
      <br />
      <sub><b>Monitor &amp; Operating Modes</b>: Live CPU/GPU RPM &amp; oscilloscope trend; mutually exclusive 4-mode authority (EC Preset / Manual PWM / Fan Curve / 7-node Dynamic Scheduler)</sub>
    </td>
    <td width="50%" align="center" valign="top">
      <img src="images/cores.png" alt="Per-Core Thermal Monitor" width="100%" />
      <br />
      <sub><b>Per-Core Monitor</b>: Min–Max thermal envelope + per-core heatmap (Abs °C / Delta ΔT) &amp; peak-hold bars with synced crosshair and click-to-lock focus</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center" valign="top">
      <img src="images/curve.png" alt="Fan Curve Editor" width="100%" />
      <br />
      <sub><b>Fan Curve · Manual Editor</b>: Linked or independent CPU/GPU curves, direct point dragging, live operating point readout, and 3 quick presets</sub>
    </td>
    <td width="50%" align="center" valign="top">
      <img src="images/smart_optimizer.png" alt="Smart Curve Optimizer" width="100%" />
      <br />
      <sub><b>Fan Curve · Smart Optimizer</b>: 30s hardware sweep calibration + passive thermal profiling with heuristic Quiet / Balanced / Cool curve search and overlay diff</sub>
    </td>
  </tr>
  <tr>
    <td colspan="2" align="center" valign="top">
      <img src="images/settings.png" alt="Curve Algorithm and Safety Settings" width="50%" />
      <br />
      <sub><b>Curve &amp; Safety Settings</b>: Smoothing, hysteresis, asymmetric slew rates, write deadband, PWM clamp, thermal fail-safe, and EC auto-restore on exit; includes System Tray, dual-mode auto-updater, and zh-CN / en-US UI</sub>
    </td>
  </tr>
</table>

---

## Supported Hardware & Architecture

- **Verified Hardware**: ASUS TUF Gaming F15 (`FX506HM`, i7-11800H + RTX 3060)
- **Low-Level Interfaces**:
  - `\\.\ATKACPI` (`IOCTL 0x0022240C`): Reads fan RPM and switches BIOS/EC performance presets
  - `AsusWinIO64.dll` (embedded, auto-elevated to `SYSTEM` via embedded `PsExec64.exe`): Takes over EC PWM duty for 0–100% manual and curve control
  - `nvml.dll`: Reads NVIDIA GPU core temperature, real-time power draw, and device model name directly

---

## Project Structure

```text
ASUS-Rust-FanControl/
├── Cargo.toml                  # Crate manifest and LTO size optimization
├── build.rs                    # Embeds icon/manifest and injects build date & toolchain metadata
├── build.ps1                   # One-click Release build script
├── CHANGELOG.zh-CN.md          # Simplified Chinese changelog
├── CHANGELOG.en-US.md          # English changelog
├── 3rdparty/                   # Third-party hardware binaries (AsusWinIO64 / PsExec64)
├── assets/                     # Editable vector logo (logo.svg), multi-size fan.ico, and manifest
├── i18n/                       # Localization dictionaries (zh-CN.toml / en-US.toml)
├── images/                     # README preview screenshots
└── src/
    ├── main.rs                 # Entry point, single-instance lock, and SYSTEM auto-elevation
    ├── config/                 # TOML configuration model, validation, and persistence
    ├── core/                   # Mutually exclusive modes, fan curve engine, smart optimizer, and telemetry buffer
    ├── hardware/               # ATKACPI / AsusWinIO64 / NVML / Mock clients and background worker
    ├── i18n/                   # Compile-time localization and changelog loader
    └── ui/                     # Native Win32/GDI+ canvas engine, themes, and application views
```

---

## Build from Source

### Prerequisites

- Windows 10 / 11 x64
- Rust toolchain (`stable-x86_64-pc-windows-gnu`) and MinGW64 (`gcc` / `windres`)

### Build & Test Commands

```powershell
# Run unit tests
cargo test --no-default-features

# Build Release binary (outputs ASUS-TUF-Fan-Control-v0.2.1-windows-x86_64.exe)
.\build.ps1

# Run offline mock mode for UI testing without touching EC/ACPI
cargo run --no-default-features -- --mock
```

---

## Acknowledgments & Disclaimer

- This utility directly writes to EC / ACPI fan registers; configure fan curves responsibly and keep **Fail-Safe** and **Restore EC Auto Control on Exit** enabled
- Third-party components `AsusWinIO64.dll` and `PsExec64.exe` remain the copyright of their respective owners
