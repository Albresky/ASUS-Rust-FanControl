# Changelog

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
