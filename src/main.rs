#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod core;
mod hardware;
mod i18n;
mod ui;

use crate::config::AppConfig;
use crate::hardware::resources::{
    is_system_account, try_relaunch_as_system, SingleInstanceGuard,
};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let from_psexec = args.iter().any(|a| a.eq_ignore_ascii_case("--from-psexec"));
    let no_elevate = args.iter().any(|a| a.eq_ignore_ascii_case("--no-elevate"));
    let mock_mode = args.iter().any(|a| a.eq_ignore_ascii_case("--mock"));

    let config_path = AppConfig::default_config_path();
    let cfg = AppConfig::load_or_default(&config_path);

    // Clean leftover .old binary from previous portable update, and apply any staged auto-update
    if !mock_mode {
        core::updater::cleanup_old_binary();
        if cfg.hardware.auto_update_enabled && core::updater::apply_staged_update_on_startup() {
            return;
        }
    }

    // Relaunch as SYSTEM via embedded PsExec64 so AsusWinIO64.dll can access \\.\AsusSAIO
    if !mock_mode
        && cfg.hardware.auto_elevate_system
        && !is_system_account()
        && !from_psexec
        && !no_elevate
    {
        if try_relaunch_as_system() {
            return;
        }
    }

    // Single instance protection (bypassed in --mock mode for dev testing)
    let _instance_guard = if mock_mode {
        None
    } else {
        match SingleInstanceGuard::acquire(r"Global\TufFanControl_FX506HM_SingleInstance") {
            Some(g) => Some(g),
            None => return,
        }
    };

    ui::app::run_native_window(cfg, config_path, mock_mode);
}
