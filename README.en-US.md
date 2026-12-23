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

## Screenshots

<table width="100%">
  <tr>
    <td width="50%" align="center">
      <img src="images/monitor.png" alt="Real-time Monitor & Operating Modes" width="100%" />
      <br />
      <sub>Real-time Monitor & Mutually Exclusive Operating Modes</sub>
    </td>
    <td width="50%" align="center">
      <img src="images/curve.png" alt="Interactive Fan Curve Editor" width="100%" />
      <br />
      <sub>Interactive Fan Curve Editor</sub>
    </td>
  </tr>
</table>

---

## Key Features

- **Ultra-Lightweight**: Pure native Rust + Win32 + GDI/GDI+ double-buffered rendering using only **~4.5 MB** RAM, with zero OpenGL driver overhead, no dGPU wakeups, and a **<3 MB** standalone binary
- **Mutually Exclusive Fan Control**: Clean 4-way switch between **EC Preset** (Silent / Performance / Turbo), **Manual PWM**, **Fan Curve**, and **Dynamic Scheduler** to prevent firmware and software conflicts
- **Multi-Threaded Dynamic Thermal Scheduler**: Dedicated router thread tracks CPU/GPU temps, `dT/dt`, CPU load, and GPU power to smoothly cross-fade across 7 thermal regime nodes with 95°C thermal-wall saturation clamping (25.1% lower frequency-weighted loss across 10 real-world workloads)
- **Dual Curve Control Schemes**: Supports both **CPU+GPU Linked** and **CPU / GPU Independent** fan curves with direct node dragging, rolling-average smoothing, downward hysteresis, asymmetric slew-rate limiting, EC write deadband, and thermal fail-safe override
- **Smart Curve Optimizer**: Combines automated 30s fan hardware sweep calibration (spin-up deadband / max RPM / acoustic knee) with passive online thermal profiling (idle floor / P90 load / power draw) and heuristic multi-objective search with live curve comparison
- **Thermal Oscilloscope & Per-Core Monitor**: Anti-aliased thin traces, multi-range time windows, hover crosshair readout, and live 0s edge tracking, plus a dedicated dual-layer Per-Core view (Min–Max Envelope Band + Abs/Delta Heatmap + Live Peak-Hold Bars + ΔT spread diagnostic)
- **Installer, System Tray & Dual-Mode Auto-Updater**: Ships both Inno Setup installer and standalone portable binary; closes cleanly into the Windows System Tray (`Show GUI` / `Exit`); zero-dependency WinHTTP + SHA-256 updater supporting both prompt-on-update and silent next-launch staging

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
