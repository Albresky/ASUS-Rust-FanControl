# Changelog

## v0.2.5 (2026-12-27)
- Fixed per-core heatmap showing nearly identical temperatures under light-to-moderate loads by applying a non-linear Turbo/C0 power curve (`load^0.45`) and refining die thermal coupling weights
- Fixed missing "Pin to taskbar" entry when running elevated as `SYSTEM` by registering explicit `AppUserModelID` and `RelaunchCommand` window properties via `SHGetPropertyStoreForWindow`

## v0.2.4 (2026-12-24)
- Added Inno Setup 6 Windows Installer (`setup-x86_64.exe`) with `Program Files` install, shortcuts, optional UAC-free auto-start task, silent upgrade support, and clean uninstall task removal, alongside the standalone portable executable (`portable-x86_64.exe`)
- Added zero-dependency WinHTTP + pure-Rust SHA-256 dual-mode auto-updater verifying `SHA256SUMS.txt` directly from GitHub Releases: prompts before updating by default, or stages verified updates silently for next-launch apply when Auto-Update is enabled in Settings → About
- Added native Win32 System Tray support (`Shell_NotifyIconW`): closing to tray hides the window from the taskbar into the notification area with left-click restore, right-click `Show GUI` / `Exit` menu, and automatic `TaskbarCreated` recovery
- Shortened Per-Core monitor section headings (`Core Spread` / `Thermal Envelope` / `Core Heatmap` / `Core Bars`) to prevent truncation

## v0.2.3 (2026-12-24)
- Added dedicated Per-Core thermal monitoring view featuring a dual-layer linked layout (Upper Envelope Band + Lower Heatmap / Live Bars) to eliminate spaghetti-chart clutter
- Added top diagnostic summary strip showing live maximum core spread `ΔT (C#)` (amber alert at ≥10°C), core median temperature, and transparent `EC+Load Est` source badge with `?` tooltip
- Upper Envelope Band renders semi-transparent `Min–Max` spread shading, median curve, and hotspot trace, with click-to-lock focus for any individual core
- Lower detail view switches between Per-Core Thermal Timeline Heatmap (`Abs °C` / `Delta ΔT` color modes) and Live Per-Core Bars (with window Peak Hold tick, per-core load, and By Core / By Temp sorting), with synchronized timeline hover crosshair
- Added zero-driver per-physical-core utilization sampling via Win32 `ntdll!NtQuerySystemInformation` with silicon die thermal coupling estimator and full zh-CN / en-US localization

## v0.2.2 (2026-12-22)
- Added Dynamic Thermal Scheduler operating mode, expanding mutually exclusive fan authority to 4 modes (EC Preset / Manual PWM / Fan Curve / Dynamic)
- Added dedicated background router thread `tuf-dyn-router` (250ms cadence) routing 7 deterministic thermal regime nodes (Idle Silent / Burst Absorb / CPU Sustained / GPU Dominant / Dual Heatpipe / Cooldown / Emergency) from live CPU/GPU temps, dual-time-constant filtering, `dT/dt`, CPU load, and NVML GPU power draw
- Implemented 2.5s Bumpless Transfer cross-fading, Schmitt-trigger light-load hysteresis, and 95°C thermal-wall saturation clamping; validated across 10 real-world scenarios with 25.1% lower frequency-weighted loss and 56%–79% quieter daily acoustics
- Added live regime node badge, thermal-wall indicator, decoupled CPU/GPU PWM readout, live load/power telemetry, and Quiet / Balanced / Performance profile selector to the Monitor view

## v0.2.1 (2026-12-16)
- Added Smart Fan Curve Optimizer under Fan Curve → Smart Optimizer
- Phase 1 Active Fan Calibration: automated 30s PWM sweep (0%→100%) measuring real spin-up deadband, max CPU/GPU RPM, and acoustic efficiency knee with thermal safety abort
- Phase 2 Passive Online Thermal Learning: added NVML GPU board power draw and Win32 CPU utilization sampling to continuously learn idle floor, P90 load temperature, and high-temp events in `smart_profile.toml`
- Heuristic Multi-Objective Search: uses aeroacoustic 5th-power modeling with Simulated Annealing + coordinate refinement to generate monotonic, slope-bounded Quiet / Balanced / Cool curves with scores and overlay comparison preview

## v0.2.0 (2026-12-14)
- Rewritten in Rust with native Win32 + GDI/GDI+ double-buffered rendering (~4.5 MB private RAM, zero OpenGL driver overhead)
- Redesigned UI following Armoury Crate Light & TUF Gaming Dark themes with automatic Windows theme sync, Microsoft YaHei typography, and unified borderless title bar
- Enforced mutually exclusive fan control modes (EC Preset / Manual PWM / Fan Curve) to eliminate hardware control conflicts
- Upgraded thermal oscilloscope chart with anti-aliased thin lines, configurable time windows (30s–600s), fine gridlines, hover crosshair readout, and live 0s edge temperature tracking
- Added interactive Fan Curve editor supporting both CPU+GPU Linked and Independent dual-channel schemes, with direct node dragging, per-node & live temperature labels, and active preset highlighting
- Added multi-tab Settings (including About & localized Changelog) with circular `?` parameter tooltips, UAC-free Task Scheduler auto-start, close-to-taskbar confirmation dialog, log export, and zh-CN / en-US i18n
- Displayed live detected CPU & GPU hardware model names on telemetry cards and unified TUF-inspired editable SVG / multi-size ICO branding across EXE, taskbar, and title bar

## v0.1.0
- Initial C# (.NET Framework 4.x / WPF) desktop GUI prototype for ASUS TUF FX506HM
- Implemented ATKACPI thermal profiles, AsusWinIO64 manual PWM via PsExec SYSTEM elevation, NVML GPU temperature reading, and basic fan curve engine

## v0.0.1
- Initial release: ASUS TUF FX506HM ATKACPI / AsusWinIO64 register research and CLI fan control prototype
