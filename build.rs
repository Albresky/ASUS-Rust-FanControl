use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/fan.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=3rdparty/asus/AsusWinIO64.dll");
    println!("cargo:rerun-if-changed=3rdparty/sysinternals/PsExec64.exe");
    println!("cargo:rerun-if-changed=i18n/zh-CN.toml");
    println!("cargo:rerun-if-changed=i18n/en-US.toml");
    println!("cargo:rerun-if-changed=CHANGELOG.zh-CN.md");
    println!("cargo:rerun-if-changed=CHANGELOG.en-US.md");

    // Inject build date (local time via PowerShell on Windows, fallback to unknown)
    let build_date = Command::new("powershell")
        .args(["-NoProfile", "-Command", "Get-Date -Format 'yyyy-MM-dd HH:mm'"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=TUF_BUILD_DATE={build_date}");

    // Inject rustc version
    let rustc_bin = env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let rustc_ver = Command::new(rustc_bin)
        .arg("--version")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| {
            // "rustc 1.100.1 (hash date)" -> "Rust 1.100.1"
            let parts: Vec<&str> = s.split_whitespace().collect();
            if parts.len() >= 2 {
                format!("Rust {}", parts[1])
            } else {
                s.trim().to_string()
            }
        })
        .unwrap_or_else(|| "Rust".into());
    let target = env::var("TARGET").unwrap_or_else(|_| "x86_64-pc-windows-gnu".into());
    println!("cargo:rustc-env=TUF_TOOLCHAIN={rustc_ver} ({target}) + Win32 / GDI+");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let res_obj = out_dir.join("app_res.o");

    let mut cmd = Command::new("windres");
    cmd.arg("assets/app.rc")
        .arg("-I")
        .arg("assets")
        .arg("-O")
        .arg("coff")
        .arg("-o")
        .arg(&res_obj);

    if env::var("CARGO_FEATURE_ADMIN_MANIFEST").is_ok() {
        cmd.arg("-DEMBED_ADMIN_MANIFEST");
    }

    let status = cmd
        .status()
        .expect("Failed to invoke windres. Ensure MinGW64 windres is in PATH.");
    assert!(status.success(), "windres failed to compile assets/app.rc");

    println!("cargo:rustc-link-arg={}", res_obj.display());
}
