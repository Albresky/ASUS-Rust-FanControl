use std::ffi::c_void;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

use crate::hardware::resources::to_wide_null;

const GITHUB_API_HOST: &str = "api.github.com";
const GITHUB_API_PATH: &str = "/repos/Albresky/ASUS-Rust-FanControl/releases/latest";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StagedUpdateMeta {
    pub version: String,
    pub file_path: String,
    pub sha256: String,
    pub is_installer: bool,
}

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub version: String,
    #[allow(dead_code)]
    pub release_url: String,
    pub asset_name: String,
    pub asset_url: String,
    pub sha256_url: Option<String>,
    pub is_installer: bool,
}

#[derive(Debug, Clone)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading { version: String, progress_pct: u8 },
    StagedReady(StagedUpdateMeta),
    Error(String),
}

impl Default for UpdateState {
    fn default() -> Self {
        Self::Idle
    }
}

/// Returns true if the current executable lives inside an Inno Setup installation.
pub fn is_installed_copy() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("unins000.exe").exists()))
        .unwrap_or(false)
}

/// Shared staging directory accessible to both SYSTEM and standard user accounts.
pub fn staged_dir() -> PathBuf {
    let base = std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    base.join("ASUS-TUF-Fan-Control").join("staged_update")
}

fn pending_meta_path() -> PathBuf {
    staged_dir().join("pending.toml")
}

/// Deletes any leftover `<exe>.old` binary from a previous portable self-update.
pub fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let old = PathBuf::from(format!("{}.old", exe.to_string_lossy()));
        if old.exists() {
            let _ = fs::remove_file(old);
        }
    }
}

/// Loads staged update metadata if a valid, newer staged update file is waiting.
pub fn load_valid_staged_update() -> Option<StagedUpdateMeta> {
    let meta_path = pending_meta_path();
    let raw = fs::read_to_string(&meta_path).ok()?;
    let meta: StagedUpdateMeta = toml::from_str(&raw).ok()?;
    let cur = env!("CARGO_PKG_VERSION");
    if !is_newer_version(cur, &meta.version) {
        let _ = fs::remove_file(&meta_path);
        return None;
    }
    let fp = Path::new(&meta.file_path);
    if !fp.exists() {
        let _ = fs::remove_file(&meta_path);
        return None;
    }
    Some(meta)
}

/// Called early in `main()` before launching the GUI: if a verified staged update is pending,
/// applies it (installer silent upgrade or portable atomic swap) and returns `true` so caller exits.
pub fn apply_staged_update_on_startup() -> bool {
    let Some(meta) = load_valid_staged_update() else {
        return false;
    };
    let path = Path::new(&meta.file_path);
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    let actual = sha256_hex(&bytes);
    if !actual.eq_ignore_ascii_case(&meta.sha256) {
        let _ = fs::remove_file(path);
        let _ = fs::remove_file(pending_meta_path());
        return false;
    }
    let _ = fs::remove_file(pending_meta_path());
    apply_verified_file(path, meta.is_installer).is_ok()
}

/// Applies an already-verified update file (either Inno Setup installer or portable single-file EXE).
pub fn apply_verified_file(staged_file: &Path, is_installer: bool) -> Result<(), String> {
    if is_installer {
        Command::new(staged_file)
            .args([
                "/VERYSILENT",
                "/SUPPRESSMSGBOXES",
                "/NORESTART",
                "/CLOSEAPPLICATIONS",
                "/RESTARTAPPLICATIONS",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("launch installer failed: {e}"))?;
        Ok(())
    } else {
        let cur_exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let old_exe = PathBuf::from(format!("{}.old", cur_exe.to_string_lossy()));
        let _ = fs::remove_file(&old_exe);
        fs::rename(&cur_exe, &old_exe).map_err(|e| format!("rename current exe failed: {e}"))?;
        if let Err(e) = fs::copy(staged_file, &cur_exe) {
            let _ = fs::rename(&old_exe, &cur_exe);
            return Err(format!("copy new exe failed: {e}"));
        }
        let _ = fs::remove_file(staged_file);
        Command::new(&cur_exe)
            .spawn()
            .map_err(|e| format!("relaunch new exe failed: {e}"))?;
        Ok(())
    }
}

/// Background updater manager shared with the UI.
pub struct UpdateManager {
    pub state: Arc<Mutex<UpdateState>>,
    busy: Arc<Mutex<bool>>,
}

impl UpdateManager {
    pub fn new() -> Self {
        let initial = match load_valid_staged_update() {
            Some(meta) => UpdateState::StagedReady(meta),
            None => UpdateState::Idle,
        };
        Self {
            state: Arc::new(Mutex::new(initial)),
            busy: Arc::new(Mutex::new(false)),
        }
    }

    pub fn snapshot(&self) -> UpdateState {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    /// Triggers a background version check. If `auto_stage` is true (Auto-Update enabled),
    /// automatically downloads & verifies the update into staging for next-startup apply.
    pub fn check_async(&self, auto_stage: bool, delay_secs: u64, on_done: impl Fn() + Send + 'static) {
        {
            let mut b = self.busy.lock().unwrap();
            if *b {
                return;
            }
            *b = true;
        }
        if delay_secs == 0 {
            *self.state.lock().unwrap() = UpdateState::Checking;
            on_done();
        }
        let st = Arc::clone(&self.state);
        let busy = Arc::clone(&self.busy);
        thread::Builder::new()
            .name("tuf-updater".into())
            .spawn(move || {
                if delay_secs > 0 {
                    thread::sleep(Duration::from_secs(delay_secs));
                }
                match fetch_latest_release() {
                    Ok(Some(info)) => {
                        if auto_stage {
                            stage_release(&info, &st, &on_done);
                        } else {
                            *st.lock().unwrap() = UpdateState::Available(info);
                        }
                    }
                    Ok(None) => {
                        // Only overwrite if not already staged
                        let mut g = st.lock().unwrap();
                        if !matches!(*g, UpdateState::StagedReady(_)) {
                            *g = UpdateState::UpToDate;
                        }
                    }
                    Err(e) => {
                        if delay_secs == 0 {
                            *st.lock().unwrap() = UpdateState::Error(e);
                        } else {
                            // Silent fail on startup background check
                            let mut g = st.lock().unwrap();
                            if matches!(*g, UpdateState::Checking) {
                                *g = UpdateState::Idle;
                            }
                        }
                    }
                }
                *busy.lock().unwrap() = false;
                on_done();
            })
            .ok();
    }

    /// Downloads & verifies a discovered release into staging, then notifies UI to apply immediately.
    pub fn download_and_stage_async(
        &self,
        info: ReleaseInfo,
        on_progress: impl Fn() + Send + Sync + 'static,
    ) {
        {
            let mut b = self.busy.lock().unwrap();
            if *b {
                return;
            }
            *b = true;
        }
        let st = Arc::clone(&self.state);
        let busy = Arc::clone(&self.busy);
        thread::Builder::new()
            .name("tuf-updater-dl".into())
            .spawn(move || {
                stage_release(&info, &st, &on_progress);
                *busy.lock().unwrap() = false;
                on_progress();
            })
            .ok();
    }
}

fn stage_release(info: &ReleaseInfo, st: &Arc<Mutex<UpdateState>>, notify: &dyn Fn()) {
    *st.lock().unwrap() = UpdateState::Downloading {
        version: info.version.clone(),
        progress_pct: 5,
    };
    notify();

    // 1. Fetch expected SHA-256 from SHA256SUMS.txt (mandatory integrity check)
    let expected_sha = match &info.sha256_url {
        Some(url) => match http_get_bytes(url, None) {
            Ok(bytes) => {
                let txt = String::from_utf8_lossy(&bytes);
                match parse_sha256_for_asset(&txt, &info.asset_name) {
                    Some(h) => h,
                    None => {
                        *st.lock().unwrap() =
                            UpdateState::Error("SHA256SUMS missing asset entry".into());
                        return;
                    }
                }
            }
            Err(e) => {
                *st.lock().unwrap() = UpdateState::Error(format!("SHA256SUMS: {e}"));
                return;
            }
        },
        None => {
            *st.lock().unwrap() = UpdateState::Error("Release missing SHA256SUMS.txt".into());
            return;
        }
    };

    // 2. Download binary asset
    let st_cb = Arc::clone(st);
    let ver_cb = info.version.clone();
    let bytes = match http_get_bytes(
        &info.asset_url,
        Some(&move |pct| {
            *st_cb.lock().unwrap() = UpdateState::Downloading {
                version: ver_cb.clone(),
                progress_pct: pct,
            };
            notify();
        }),
    ) {
        Ok(b) => b,
        Err(e) => {
            *st.lock().unwrap() = UpdateState::Error(e);
            return;
        }
    };

    // 3. Verify SHA-256
    let actual_sha = sha256_hex(&bytes);
    if !actual_sha.eq_ignore_ascii_case(&expected_sha) {
        *st.lock().unwrap() = UpdateState::Error("SHA256 checksum mismatch".into());
        return;
    }

    // 4. Write staged file + pending.toml atomically
    let dir = staged_dir();
    if let Err(e) = fs::create_dir_all(&dir) {
        *st.lock().unwrap() = UpdateState::Error(format!("mkdir staged: {e}"));
        return;
    }
    let target_file = dir.join(&info.asset_name);
    if let Err(e) = fs::write(&target_file, &bytes) {
        *st.lock().unwrap() = UpdateState::Error(format!("write staged: {e}"));
        return;
    }

    let meta = StagedUpdateMeta {
        version: info.version.clone(),
        file_path: target_file.to_string_lossy().to_string(),
        sha256: expected_sha,
        is_installer: info.is_installer,
    };
    if let Ok(toml_s) = toml::to_string_pretty(&meta) {
        let _ = fs::write(pending_meta_path(), toml_s);
    }

    *st.lock().unwrap() = UpdateState::StagedReady(meta);
}

fn fetch_latest_release() -> Result<Option<ReleaseInfo>, String> {
    let url = format!("https://{GITHUB_API_HOST}{GITHUB_API_PATH}");
    let body = http_get_bytes(&url, None)?;
    let text = String::from_utf8_lossy(&body);

    let tag = extract_json_str(&text, "tag_name").ok_or("invalid GitHub API response")?;
    let cur = env!("CARGO_PKG_VERSION");
    if !is_newer_version(cur, &tag) {
        return Ok(None);
    }
    let release_url = extract_json_str(&text, "html_url")
        .unwrap_or_else(|| "https://github.com/Albresky/ASUS-Rust-FanControl/releases/latest".into());

    let assets = extract_release_assets(&text);
    let installed = is_installed_copy();

    let sha256_url = assets
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("SHA256SUMS.txt"))
        .map(|(_, u)| u.clone());

    // Pick setup installer for installed copies, portable (or legacy windows-x86_64) for portable copies
    let chosen = if installed {
        assets
            .iter()
            .find(|(n, _)| n.ends_with(".exe") && n.to_ascii_lowercase().contains("setup"))
            .or_else(|| assets.iter().find(|(n, _)| n.ends_with(".exe")))
    } else {
        assets
            .iter()
            .find(|(n, _)| n.ends_with(".exe") && n.to_ascii_lowercase().contains("portable"))
            .or_else(|| {
                assets
                    .iter()
                    .find(|(n, _)| n.ends_with(".exe") && !n.to_ascii_lowercase().contains("setup"))
            })
    };

    let (asset_name, asset_url) = chosen.cloned().ok_or("no compatible .exe asset in release")?;
    let is_inst = asset_name.to_ascii_lowercase().contains("setup");

    Ok(Some(ReleaseInfo {
        version: tag,
        release_url,
        asset_name,
        asset_url,
        sha256_url,
        is_installer: is_inst,
    }))
}

pub fn parse_semver(s: &str) -> (u32, u32, u32) {
    let clean = s.trim().trim_start_matches(['v', 'V']);
    let mut parts = clean.split('.');
    let a = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let b = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let c = parts
        .next()
        .and_then(|x| x.split('-').next())
        .and_then(|x| x.parse().ok())
        .unwrap_or(0);
    (a, b, c)
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    parse_semver(candidate) > parse_semver(current)
}

pub fn parse_sha256_for_asset(sums_txt: &str, asset_name: &str) -> Option<String> {
    for line in sums_txt.lines() {
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        let mut it = trimmed.split_whitespace();
        let hash = it.next()?;
        let name = it.next().unwrap_or("");
        if hash.len() == 64 && name.eq_ignore_ascii_case(asset_name) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn extract_json_str(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = json.find(&needle)?;
    let rest = &json[pos + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if !after.starts_with('"') {
        return None;
    }
    parse_json_quoted(&after[1..])
}

fn parse_json_quoted(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => {
                if let Some(esc) = chars.next() {
                    match esc {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'n' => out.push('\n'),
                        _ => out.push(esc),
                    }
                }
            }
            _ => out.push(c),
        }
    }
    None
}

fn extract_release_assets(json: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Some(pos) = json.find("\"assets\"") else {
        return out;
    };
    let mut slice = &json[pos..];
    while let Some(dl_pos) = slice.find("\"browser_download_url\"") {
        let before = &slice[..dl_pos];
        let after = &slice[dl_pos + "\"browser_download_url\"".len()..];
        let url = after
            .find(':')
            .and_then(|c| after[c + 1..].trim_start().strip_prefix('"'))
            .and_then(parse_json_quoted);
        // Find the closest preceding "name" in the same asset object
        let name = before
            .rfind("\"name\"")
            .and_then(|np| {
                let s = &before[np + "\"name\"".len()..];
                s.find(':')
                    .and_then(|c| s[c + 1..].trim_start().strip_prefix('"'))
                    .and_then(parse_json_quoted)
            });
        if let (Some(n), Some(u)) = (name, url) {
            out.push((n, u));
        }
        slice = after;
    }
    out
}

// --- Zero-dependency Windows WinHTTP HTTPS client ---
type HInternet = *mut c_void;
type FnWinHttpOpen = unsafe extern "system" fn(*const u16, u32, *const u16, *const u16, u32) -> HInternet;
type FnWinHttpConnect = unsafe extern "system" fn(HInternet, *const u16, u16, u32) -> HInternet;
type FnWinHttpOpenRequest = unsafe extern "system" fn(
    HInternet,
    *const u16,
    *const u16,
    *const u16,
    *const u16,
    *const *const u16,
    u32,
) -> HInternet;
type FnWinHttpSendRequest =
    unsafe extern "system" fn(HInternet, *const u16, u32, *mut c_void, u32, u32, usize) -> i32;
type FnWinHttpReceiveResponse = unsafe extern "system" fn(HInternet, *mut c_void) -> i32;
type FnWinHttpQueryHeaders = unsafe extern "system" fn(
    HInternet,
    u32,
    *const u16,
    *mut c_void,
    *mut u32,
    *mut u32,
) -> i32;
type FnWinHttpQueryDataAvailable = unsafe extern "system" fn(HInternet, *mut u32) -> i32;
type FnWinHttpReadData = unsafe extern "system" fn(HInternet, *mut c_void, u32, *mut u32) -> i32;
type FnWinHttpSetTimeouts = unsafe extern "system" fn(HInternet, i32, i32, i32, i32) -> i32;
type FnWinHttpCloseHandle = unsafe extern "system" fn(HInternet) -> i32;

unsafe fn winhttp_sym<T: Copy>(h: HMODULE, name: &str) -> Option<T> {
    let c = std::ffi::CString::new(name).ok()?;
    let p = GetProcAddress(h, c.as_ptr() as *const u8)?;
    let addr = p as usize;
    Some(std::mem::transmute_copy(&addr))
}

fn split_https_url(url: &str) -> Result<(String, String), String> {
    let stripped = url
        .strip_prefix("https://")
        .ok_or("only https:// URLs are permitted")?;
    match stripped.find('/') {
        Some(idx) => Ok((stripped[..idx].to_string(), stripped[idx..].to_string())),
        None => Ok((stripped.to_string(), "/".to_string())),
    }
}

fn http_get_bytes(url: &str, on_pct: Option<&dyn Fn(u8)>) -> Result<Vec<u8>, String> {
    let (host, path) = split_https_url(url)?;
    let dll = to_wide_null("winhttp.dll");
    let hmod = unsafe { LoadLibraryW(dll.as_ptr()) };
    if hmod.is_null() {
        return Err("winhttp.dll unavailable".into());
    }

    let res = unsafe {
        let open: FnWinHttpOpen = winhttp_sym(hmod, "WinHttpOpen").ok_or("WinHttpOpen")?;
        let connect: FnWinHttpConnect =
            winhttp_sym(hmod, "WinHttpConnect").ok_or("WinHttpConnect")?;
        let open_req: FnWinHttpOpenRequest =
            winhttp_sym(hmod, "WinHttpOpenRequest").ok_or("WinHttpOpenRequest")?;
        let send_req: FnWinHttpSendRequest =
            winhttp_sym(hmod, "WinHttpSendRequest").ok_or("WinHttpSendRequest")?;
        let recv_resp: FnWinHttpReceiveResponse =
            winhttp_sym(hmod, "WinHttpReceiveResponse").ok_or("WinHttpReceiveResponse")?;
        let query_hdr: FnWinHttpQueryHeaders =
            winhttp_sym(hmod, "WinHttpQueryHeaders").ok_or("WinHttpQueryHeaders")?;
        let query_avail: FnWinHttpQueryDataAvailable =
            winhttp_sym(hmod, "WinHttpQueryDataAvailable").ok_or("WinHttpQueryDataAvailable")?;
        let read_data: FnWinHttpReadData =
            winhttp_sym(hmod, "WinHttpReadData").ok_or("WinHttpReadData")?;
        let set_timeouts: Option<FnWinHttpSetTimeouts> = winhttp_sym(hmod, "WinHttpSetTimeouts");
        let close: FnWinHttpCloseHandle =
            winhttp_sym(hmod, "WinHttpCloseHandle").ok_or("WinHttpCloseHandle")?;

        let ua = to_wide_null(&format!("ASUS-TUF-Fan-Control/{}", env!("CARGO_PKG_VERSION")));
        // WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY = 4
        let h_sess = open(ua.as_ptr(), 4, std::ptr::null(), std::ptr::null(), 0);
        if h_sess.is_null() {
            return Err("WinHttpOpen failed".into());
        }
        if let Some(st) = set_timeouts {
            st(h_sess, 5000, 6000, 10000, 20000);
        }

        let w_host = to_wide_null(&host);
        let h_conn = connect(h_sess, w_host.as_ptr(), 443, 0);
        if h_conn.is_null() {
            close(h_sess);
            return Err("WinHttpConnect failed".into());
        }

        let w_get = to_wide_null("GET");
        let w_path = to_wide_null(&path);
        // WINHTTP_FLAG_SECURE = 0x00800000
        let h_req = open_req(
            h_conn,
            w_get.as_ptr(),
            w_path.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            0x0080_0000,
        );
        if h_req.is_null() {
            close(h_conn);
            close(h_sess);
            return Err("WinHttpOpenRequest failed".into());
        }

        let hdrs = to_wide_null("Accept: application/vnd.github+json\r\n");
        let sent = send_req(
            h_req,
            hdrs.as_ptr(),
            u32::MAX,
            std::ptr::null_mut(),
            0,
            0,
            0,
        );
        if sent == 0 || recv_resp(h_req, std::ptr::null_mut()) == 0 {
            close(h_req);
            close(h_conn);
            close(h_sess);
            return Err("network request failed".into());
        }

        // Check HTTP status code (WINHTTP_QUERY_STATUS_CODE = 19 | WINHTTP_QUERY_FLAG_NUMBER = 0x20000000)
        let mut status_code = 0u32;
        let mut len = std::mem::size_of::<u32>() as u32;
        query_hdr(
            h_req,
            19 | 0x2000_0000,
            std::ptr::null(),
            &mut status_code as *mut u32 as *mut c_void,
            &mut len,
            std::ptr::null_mut(),
        );
        if status_code != 200 {
            close(h_req);
            close(h_conn);
            close(h_sess);
            return Err(format!("HTTP {status_code}"));
        }

        // Optional Content-Length (WINHTTP_QUERY_CONTENT_LENGTH = 5 | WINHTTP_QUERY_FLAG_NUMBER = 0x20000000)
        let mut content_len = 0u32;
        let mut cl_len = std::mem::size_of::<u32>() as u32;
        let _ = query_hdr(
            h_req,
            5 | 0x2000_0000,
            std::ptr::null(),
            &mut content_len as *mut u32 as *mut c_void,
            &mut cl_len,
            std::ptr::null_mut(),
        );

        let mut data = Vec::with_capacity((content_len as usize).min(16 * 1024 * 1024));
        let mut last_pct = 0u8;
        loop {
            let mut avail = 0u32;
            if query_avail(h_req, &mut avail) == 0 || avail == 0 {
                break;
            }
            let chunk_len = avail.min(65536) as usize;
            let old_len = data.len();
            data.resize(old_len + chunk_len, 0);
            let mut read = 0u32;
            if read_data(
                h_req,
                data[old_len..].as_mut_ptr() as *mut c_void,
                chunk_len as u32,
                &mut read,
            ) == 0
            {
                close(h_req);
                close(h_conn);
                close(h_sess);
                return Err("read failed".into());
            }
            data.truncate(old_len + read as usize);
            if let Some(cb) = on_pct {
                if content_len > 0 {
                    let pct = ((data.len() as u64 * 100) / content_len as u64).min(99) as u8;
                    if pct >= last_pct + 3 {
                        last_pct = pct;
                        cb(pct);
                    }
                }
            }
        }

        close(h_req);
        close(h_conn);
        close(h_sess);
        Ok(data)
    };

    unsafe { FreeLibrary(hmod) };
    res
}

// --- Pure Rust FIPS 180-4 SHA-256 (zero external crate overhead) ---
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        let delta = [a, b, c, d, e, f, g, hh];
        for i in 0..8 {
            h[i] = h[i].wrapping_add(delta[i]);
        }
    }
    let mut hex = String::with_capacity(64);
    for word in h {
        use std::fmt::Write as _;
        let _ = write!(hex, "{word:08x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer_version("0.2.3", "v0.2.4"));
        assert!(is_newer_version("0.2.3", "v0.3.0"));
        assert!(!is_newer_version("0.2.3", "v0.2.3"));
        assert!(!is_newer_version("0.2.4", "v0.2.3"));
    }

    #[test]
    fn sha256sums_parser_matches_asset() {
        let txt = "d096cd90e6aecb8d3fcb21ebb5b20704c3ed620760c1c4ba7266852899bb9777  ASUS-TUF-Fan-Control-v0.2.3-portable-x86_64.exe\n";
        assert_eq!(
            parse_sha256_for_asset(txt, "ASUS-TUF-Fan-Control-v0.2.3-portable-x86_64.exe").as_deref(),
            Some("d096cd90e6aecb8d3fcb21ebb5b20704c3ed620760c1c4ba7266852899bb9777")
        );
    }
}
