use std::ffi::{c_void, CString, OsStr};
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

use windows_sys::Win32::Foundation::{
    CloseHandle, FreeLibrary, GetLastError, ERROR_ALREADY_EXISTS, FILETIME, HANDLE, HWND,
};
use windows_sys::Win32::Globalization::{MultiByteToWideChar, CP_ACP};
use windows_sys::Win32::Security::{
    GetTokenInformation, IsWellKnownSid, TokenUser, WinLocalSystemSid, TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Registry::{
    RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ,
};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, GetSystemTimes, OpenProcessToken, CREATE_NO_WINDOW,
};

static EMBEDDED_ASUS_WINIO: &[u8] = include_bytes!("../../3rdparty/asus/AsusWinIO64.dll");
static EMBEDDED_PSEXEC: &[u8] = include_bytes!("../../3rdparty/sysinternals/PsExec64.exe");

pub fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn bin_work_dir() -> PathBuf {
    let base = std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    base.join("TufFanControl").join("bin")
}

fn extract_bytes(file_name: &str, data: &[u8]) -> Result<PathBuf, String> {
    let dir = bin_work_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("创建资源目录失败: {e}"))?;
    let target = dir.join(file_name);

    let need_write = match fs::metadata(&target) {
        Ok(meta) => meta.len() != data.len() as u64,
        Err(_) => true,
    };

    if need_write {
        if let Err(e) = fs::write(&target, data) {
            // If file already exists and is locked by another instance, reuse it.
            if !target.exists() {
                return Err(format!("释放资源 {file_name} 失败: {e}"));
            }
        }
    }
    Ok(target)
}

pub fn extract_asus_winio() -> Result<PathBuf, String> {
    extract_bytes("AsusWinIO64.dll", EMBEDDED_ASUS_WINIO)
}

pub fn extract_psexec() -> Result<PathBuf, String> {
    extract_bytes("PsExec64.exe", EMBEDDED_PSEXEC)
}

pub fn is_system_account() -> bool {
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut needed: u32 = 0;
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut needed);
        if needed == 0 {
            CloseHandle(token);
            return false;
        }
        let mut buf = vec![0u8; needed as usize];
        let ok = GetTokenInformation(
            token,
            TokenUser,
            buf.as_mut_ptr() as *mut _,
            needed,
            &mut needed,
        );
        CloseHandle(token);
        if ok == 0 {
            return false;
        }
        let token_user = &*(buf.as_ptr() as *const TOKEN_USER);
        IsWellKnownSid(token_user.User.Sid, WinLocalSystemSid) != 0
    }
}

pub fn try_relaunch_as_system() -> bool {
    let Ok(psexec) = extract_psexec() else {
        return false;
    };
    let Ok(self_exe) = std::env::current_exe() else {
        return false;
    };

    let status = Command::new(psexec)
        .args([
            "-accepteula",
            "-i",
            "-d",
            "-s",
            &self_exe.to_string_lossy(),
            "--from-psexec",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status();

    matches!(status, Ok(s) if s.code().unwrap_or(-1) >= 0)
}

pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl SingleInstanceGuard {
    pub fn acquire(name: &str) -> Option<Self> {
        let wide = to_wide_null(name);
        unsafe {
            let handle = CreateMutexW(std::ptr::null(), 1, wide.as_ptr());
            if handle.is_null() {
                return None;
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(handle);
                return None;
            }
            Some(Self { handle })
        }
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

#[repr(C)]
struct OpenFileNameW {
    l_struct_size: u32,
    hwnd_owner: HWND,
    h_instance: *mut c_void,
    lpstr_filter: *const u16,
    lpstr_custom_filter: *mut u16,
    n_max_cust_filter: u32,
    n_filter_index: u32,
    lpstr_file: *mut u16,
    n_max_file: u32,
    lpstr_file_title: *mut u16,
    n_max_file_title: u32,
    lpstr_initial_dir: *const u16,
    lpstr_title: *const u16,
    flags: u32,
    n_file_offset: u16,
    n_file_extension: u16,
    lpstr_def_ext: *const u16,
    l_cust_data: isize,
    lpfn_hook: *mut c_void,
    lp_template_name: *const u16,
    pv_reserved: *mut c_void,
    dw_reserved: u32,
    flags_ex: u32,
}

type FnGetSaveFileNameW = unsafe extern "system" fn(*mut OpenFileNameW) -> i32;

/// Native Win32 Save-As dialog loaded dynamically from comdlg32.dll.
pub fn save_log_file_dialog(owner: HWND, default_name: &str) -> Option<PathBuf> {
    let dll = to_wide_null("comdlg32.dll");
    let hmod = unsafe { LoadLibraryW(dll.as_ptr()) };
    if hmod.is_null() {
        return None;
    }

    let cname = CString::new("GetSaveFileNameW").ok()?;
    let proc = unsafe { GetProcAddress(hmod, cname.as_ptr() as *const u8) };
    let Some(proc_fn) = proc else {
        unsafe { FreeLibrary(hmod) };
        return None;
    };
    let get_save: FnGetSaveFileNameW = unsafe {
        let addr = proc_fn as usize;
        std::mem::transmute_copy(&addr)
    };

    let mut file_buf = vec![0u16; 1024];
    let init_w = to_wide_null(default_name);
    let copy_len = init_w.len().min(file_buf.len());
    file_buf[..copy_len].copy_from_slice(&init_w[..copy_len]);

    let filter: Vec<u16> = "Log Files (*.log;*.txt)\0*.log;*.txt\0All Files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let def_ext = to_wide_null("log");

    // OFN_OVERWRITEPROMPT (0x2) | OFN_PATHMUSTEXIST (0x800) | OFN_NOCHANGEDIR (0x8)
    let mut ofn = OpenFileNameW {
        l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
        hwnd_owner: owner,
        h_instance: std::ptr::null_mut(),
        lpstr_filter: filter.as_ptr(),
        lpstr_custom_filter: std::ptr::null_mut(),
        n_max_cust_filter: 0,
        n_filter_index: 1,
        lpstr_file: file_buf.as_mut_ptr(),
        n_max_file: file_buf.len() as u32,
        lpstr_file_title: std::ptr::null_mut(),
        n_max_file_title: 0,
        lpstr_initial_dir: std::ptr::null(),
        lpstr_title: std::ptr::null(),
        flags: 0x0000_080A,
        n_file_offset: 0,
        n_file_extension: 0,
        lpstr_def_ext: def_ext.as_ptr(),
        l_cust_data: 0,
        lpfn_hook: std::ptr::null_mut(),
        lp_template_name: std::ptr::null(),
        pv_reserved: std::ptr::null_mut(),
        dw_reserved: 0,
        flags_ex: 0,
    };

    let ok = unsafe { get_save(&mut ofn) != 0 };
    unsafe { FreeLibrary(hmod) };

    if ok {
        let nul_pos = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        let path_str = String::from_utf16_lossy(&file_buf[..nul_pos]);
        if !path_str.is_empty() {
            return Some(PathBuf::from(path_str));
        }
    }
    None
}

type FnShellExecuteW = unsafe extern "system" fn(
    HWND,
    *const u16,
    *const u16,
    *const u16,
    *const u16,
    i32,
) -> isize;

/// Opens a URL in the user's default browser (works under both standard user and SYSTEM).
pub fn open_url(owner: HWND, url: &str) {
    // Under SYSTEM session, explorer.exe delegates cleanly to the interactive user's default browser.
    if is_system_account() {
        let _ = Command::new("explorer.exe")
            .arg(url)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
        return;
    }

    let dll = to_wide_null("shell32.dll");
    let hmod = unsafe { LoadLibraryW(dll.as_ptr()) };
    if hmod.is_null() {
        let _ = Command::new("explorer.exe")
            .arg(url)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
        return;
    }
    if let Ok(cname) = CString::new("ShellExecuteW") {
        if let Some(proc_fn) = unsafe { GetProcAddress(hmod, cname.as_ptr() as *const u8) } {
            let shell_exec: FnShellExecuteW = unsafe {
                let addr = proc_fn as usize;
                std::mem::transmute_copy(&addr)
            };
            let op = to_wide_null("open");
            let target = to_wide_null(url);
            let res = unsafe {
                shell_exec(
                    owner,
                    op.as_ptr(),
                    target.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    1, // SW_SHOWNORMAL
                )
            };
            if res <= 32 {
                let _ = Command::new("explorer.exe")
                    .arg(url)
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn();
            }
        }
    }
    unsafe { FreeLibrary(hmod) };
}

const AUTOSTART_TASK_NAME: &str = "TufFanControl_AutoStart";

/// Decodes Windows ANSI/OEM command output (e.g. GBK on zh-CN Windows) into UTF-8 String.
fn decode_acp(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.trim().to_string();
    }
    unsafe {
        let needed = MultiByteToWideChar(
            CP_ACP,
            0,
            bytes.as_ptr(),
            bytes.len() as i32,
            std::ptr::null_mut(),
            0,
        );
        if needed <= 0 {
            return String::from_utf8_lossy(bytes).trim().to_string();
        }
        let mut wbuf = vec![0u16; needed as usize];
        MultiByteToWideChar(
            CP_ACP,
            0,
            bytes.as_ptr(),
            bytes.len() as i32,
            wbuf.as_mut_ptr(),
            needed,
        );
        String::from_utf16_lossy(&wbuf).trim().to_string()
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Copies UTF-8 text into the Windows clipboard (CF_UNICODETEXT).
pub fn copy_to_clipboard(owner: HWND, text: &str) -> bool {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len() * std::mem::size_of::<u16>();
    unsafe {
        if OpenClipboard(owner) == 0 {
            return false;
        }
        EmptyClipboard();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if hmem.is_null() {
            CloseClipboard();
            return false;
        }
        let ptr = GlobalLock(hmem) as *mut u16;
        if ptr.is_null() {
            CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        GlobalUnlock(hmem);
        // CF_UNICODETEXT = 13
        let ok = !SetClipboardData(13, hmem as HANDLE).is_null();
        CloseClipboard();
        ok
    }
}

/// Checks whether the highest-privilege logon scheduled task exists.
pub fn is_autostart_enabled() -> bool {
    Command::new("schtasks.exe")
        .args(["/Query", "/TN", AUTOSTART_TASK_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Enables or disables auto-start via Task Scheduler XML (works reliably under SYSTEM & Admin,
/// handles spaces in EXE path cleanly, and runs at logon with HighestAvailable without UAC).
pub fn set_autostart_enabled(enable: bool) -> Result<(), String> {
    if enable {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe_str = exe.to_string_lossy();
        let work_dir = exe
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();

        // GroupId S-1-5-32-544 = BUILTIN\Administrators (interactive logon with HighestAvailable)
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n\
<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\r\n\
  <Triggers>\r\n\
    <LogonTrigger>\r\n\
      <Enabled>true</Enabled>\r\n\
    </LogonTrigger>\r\n\
  </Triggers>\r\n\
  <Principals>\r\n\
    <Principal id=\"Author\">\r\n\
      <GroupId>S-1-5-32-544</GroupId>\r\n\
      <RunLevel>HighestAvailable</RunLevel>\r\n\
    </Principal>\r\n\
  </Principals>\r\n\
  <Settings>\r\n\
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>\r\n\
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>\r\n\
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\r\n\
    <AllowHardTerminate>true</AllowHardTerminate>\r\n\
    <StartWhenAvailable>true</StartWhenAvailable>\r\n\
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>\r\n\
    <Enabled>true</Enabled>\r\n\
    <AllowStartOnDemand>true</AllowStartOnDemand>\r\n\
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>\r\n\
  </Settings>\r\n\
  <Actions Context=\"Author\">\r\n\
    <Exec>\r\n\
      <Command>{}</Command>\r\n\
      <WorkingDirectory>{}</WorkingDirectory>\r\n\
    </Exec>\r\n\
  </Actions>\r\n\
</Task>\r\n",
            xml_escape(&exe_str),
            xml_escape(&work_dir)
        );

        let xml_path = bin_work_dir().join("autostart_task.xml");
        if let Some(p) = xml_path.parent() {
            let _ = fs::create_dir_all(p);
        }
        // Write UTF-16LE with BOM as required by Task Scheduler XML parser
        let mut utf16_bytes = Vec::with_capacity(2 + xml.len() * 2);
        utf16_bytes.extend_from_slice(&[0xFF, 0xFE]);
        for u in xml.encode_utf16() {
            utf16_bytes.extend_from_slice(&u.to_le_bytes());
        }
        fs::write(&xml_path, utf16_bytes).map_err(|e| format!("写入任务 XML 失败: {e}"))?;

        let out = Command::new("schtasks.exe")
            .args([
                "/Create",
                "/F",
                "/TN",
                AUTOSTART_TASK_NAME,
                "/XML",
                &xml_path.to_string_lossy(),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("调用 schtasks 失败: {e}"))?;

        let _ = fs::remove_file(&xml_path);

        if out.status.success() {
            Ok(())
        } else {
            let err_msg = decode_acp(&out.stderr);
            let out_msg = decode_acp(&out.stdout);
            let detail = if !err_msg.is_empty() {
                err_msg
            } else if !out_msg.is_empty() {
                out_msg
            } else {
                format!("exit code {:?}", out.status.code())
            };
            Err(format!("schtasks 创建失败: {detail}"))
        }
    } else {
        let out = Command::new("schtasks.exe")
            .args(["/Delete", "/F", "/TN", AUTOSTART_TASK_NAME])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("调用 schtasks 失败: {e}"))?;
        if out.status.success() || !is_autostart_enabled() {
            Ok(())
        } else {
            let err_msg = decode_acp(&out.stderr);
            Err(format!("schtasks 删除失败: {err_msg}"))
        }
    }
}

/// Reads CPU brand string from HKLM and trims verbose trademark suffixes for clean UI display.
pub fn read_cpu_model_name() -> Option<String> {
    let subkey = to_wide_null(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
    let value = to_wide_null("ProcessorNameString");
    let mut buf = vec![0u16; 256];
    let mut size = (buf.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut _,
            &mut size,
        )
    };
    if status != 0 {
        return None;
    }
    let nul = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let raw = String::from_utf16_lossy(&buf[..nul]);
    Some(clean_cpu_name(&raw))
}

pub fn clean_cpu_name(raw: &str) -> String {
    let s = raw
        .replace("(R)", "")
        .replace("(TM)", "")
        .replace("11th Gen ", "")
        .replace("12th Gen ", "")
        .replace("13th Gen ", "")
        .replace("14th Gen ", "")
        .replace("CPU ", "");
    let base = s.split('@').next().unwrap_or(&s);
    base.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn clean_gpu_name(raw: &str) -> String {
    raw.replace("NVIDIA GeForce ", "")
        .replace("NVIDIA ", "")
        .trim()
        .to_string()
}

/// Lightweight stateful CPU utilization sampler using Win32 GetSystemTimes.
pub struct CpuLoadSampler {
    prev_idle: u64,
    prev_total: u64,
    initialized: bool,
}

impl CpuLoadSampler {
    pub fn new() -> Self {
        Self {
            prev_idle: 0,
            prev_total: 0,
            initialized: false,
        }
    }

    pub fn sample_pct(&mut self) -> Option<f32> {
        let mut idle = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let mut kernel = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let mut user = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
        if ok == 0 {
            return None;
        }
        let to_u64 = |ft: FILETIME| ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
        let i = to_u64(idle);
        let total = to_u64(kernel).saturating_add(to_u64(user));
        if !self.initialized {
            self.prev_idle = i;
            self.prev_total = total;
            self.initialized = true;
            return None;
        }
        let di = i.saturating_sub(self.prev_idle);
        let dt = total.saturating_sub(self.prev_total);
        self.prev_idle = i;
        self.prev_total = total;
        if dt == 0 {
            return None;
        }
        let busy = dt.saturating_sub(di) as f64 / dt as f64 * 100.0;
        Some(busy.clamp(0.0, 100.0) as f32)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SystemProcessorPerformanceInfo {
    idle_time: i64,
    kernel_time: i64,
    user_time: i64,
    dpc_time: i64,
    interrupt_time: i64,
    interrupt_count: u32,
    _pad: u32,
}

type FnNtQuerySystemInformation = unsafe extern "system" fn(
    u32,
    *mut std::ffi::c_void,
    u32,
    *mut u32,
) -> i32;

/// Reads real per-core CPU utilization via ntdll!NtQuerySystemInformation and derives
/// package-anchored per-physical-core temperatures (max(T_core) == T_pkg) without
/// requiring unsafe Ring-0 MSR drivers.
pub struct PerCoreThermalEstimator {
    ntdll: windows_sys::Win32::Foundation::HMODULE,
    nt_query: Option<FnNtQuerySystemInformation>,
    logical_count: usize,
    phys_count: usize,
    prev_idle: Vec<i64>,
    prev_total: Vec<i64>,
    core_heat: Vec<f64>,
    initialized: bool,
}

impl PerCoreThermalEstimator {
    pub fn new() -> Self {
        let logical = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(8)
            .clamp(2, 64);
        let phys = if logical >= 4 && logical % 2 == 0 {
            (logical / 2).min(24)
        } else {
            logical.min(24)
        };

        let w = to_wide_null("ntdll.dll");
        let ntdll = unsafe { LoadLibraryW(w.as_ptr()) };
        let nt_query = if !ntdll.is_null() {
            CString::new("NtQuerySystemInformation")
                .ok()
                .and_then(|c| unsafe { GetProcAddress(ntdll, c.as_ptr() as *const u8) })
                .map(|p| unsafe {
                    let addr = p as usize;
                    std::mem::transmute_copy(&addr)
                })
        } else {
            None
        };

        Self {
            ntdll,
            nt_query,
            logical_count: logical,
            phys_count: phys,
            prev_idle: vec![0; logical],
            prev_total: vec![0; logical],
            core_heat: vec![0.15; phys],
            initialized: false,
        }
    }

    pub fn sample(&mut self, pkg_temp: Option<u8>) -> (Vec<u8>, Vec<f32>) {
        let mut logical_loads = vec![0.0_f32; self.logical_count];
        if let Some(qfn) = self.nt_query {
            let mut buf = vec![SystemProcessorPerformanceInfo::default(); self.logical_count];
            let byte_len =
                (buf.len() * std::mem::size_of::<SystemProcessorPerformanceInfo>()) as u32;
            let mut ret_len = 0u32;
            let status = unsafe {
                qfn(
                    8, // SystemProcessorPerformanceInformation
                    buf.as_mut_ptr() as *mut std::ffi::c_void,
                    byte_len,
                    &mut ret_len,
                )
            };
            if status >= 0 {
                let valid_n = (ret_len as usize
                    / std::mem::size_of::<SystemProcessorPerformanceInfo>())
                .min(self.logical_count);
                for i in 0..valid_n {
                    let idle = buf[i].idle_time;
                    let total = buf[i].kernel_time.saturating_add(buf[i].user_time);
                    if self.initialized {
                        let di = idle.saturating_sub(self.prev_idle[i]).max(0);
                        let dt = total.saturating_sub(self.prev_total[i]).max(0);
                        if dt > 0 {
                            logical_loads[i] =
                                ((dt - di) as f64 / dt as f64 * 100.0).clamp(0.0, 100.0) as f32;
                        }
                    }
                    self.prev_idle[i] = idle;
                    self.prev_total[i] = total;
                }
                self.initialized = true;
            }
        }

        // Collapse logical SMT threads into physical cores
        let mut phys_loads = vec![0.0_f32; self.phys_count];
        let stride = (self.logical_count / self.phys_count.max(1)).max(1);
        for c in 0..self.phys_count {
            let start = c * stride;
            let end = (start + stride).min(self.logical_count);
            if start < end {
                let max_l = logical_loads[start..end]
                    .iter()
                    .copied()
                    .fold(0.0_f32, f32::max);
                let avg_l = logical_loads[start..end].iter().sum::<f32>() / (end - start) as f32;
                // Physical core heat responds mostly to max thread activity + SMT contribution
                phys_loads[c] = (max_l * 0.72 + avg_l * 0.28).clamp(0.0, 100.0);
            }
        }

        // Update first-order RC heat state per physical core
        for c in 0..self.phys_count {
            let target = (phys_loads[c] as f64) / 100.0;
            let alpha = if target > self.core_heat[c] { 0.50 } else { 0.26 };
            self.core_heat[c] += alpha * (target - self.core_heat[c]);
        }

        let Some(tp) = pkg_temp else {
            return (Vec::new(), phys_loads);
        };

        // Non-linear Turbo/C0 power curve: waking a core from C6 sleep (0% -> 10%) jumps Vcore
        // and frequency sharply (P ~ load^0.45), creating real thermal contrast between active and idle cores.
        let power_levels: Vec<f64> = self
            .core_heat
            .iter()
            .map(|&h| h.clamp(0.0, 1.0).powf(0.45))
            .collect();
        let die_avg = power_levels.iter().sum::<f64>() / (self.phys_count.max(1) as f64);
        let mut coupled = vec![0.0_f64; self.phys_count];
        for c in 0..self.phys_count {
            let left = power_levels[c.saturating_sub(1)];
            let right = power_levels[(c + 1).min(self.phys_count - 1)];
            coupled[c] = power_levels[c] * 0.78 + die_avg * 0.12 + (left + right) * 0.05;
        }

        let max_h = coupled.iter().copied().fold(0.0_f64, f64::max);
        let headroom = ((tp as f64) - 38.0).clamp(0.0, 58.0);
        // Scale spread across active vs sleeping cores (up to ~14C at high package temp)
        let spread_scale = (headroom * 0.34).clamp(4.0, 15.0);

        let mut temps = Vec::with_capacity(self.phys_count);
        for &h in &coupled {
            let drop_c = (max_h - h).max(0.0) * spread_scale;
            let t = ((tp as f64) - drop_c).clamp(30.0, tp as f64).round() as u8;
            temps.push(t);
        }
        (temps, phys_loads)
    }
}

impl Drop for PerCoreThermalEstimator {
    fn drop(&mut self) {
        if !self.ntdll.is_null() {
            unsafe { FreeLibrary(self.ntdll) };
            self.ntdll = std::ptr::null_mut();
        }
    }
}

// --- Windows Taskbar Identity (AppUserModelID + RelaunchCommand) ---
// Enables "Pin to taskbar" even when the process runs elevated as NT AUTHORITY\SYSTEM.

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PropertyKey {
    fmtid: Guid,
    pid: u32,
}

#[repr(C)]
struct PropVariant {
    vt: u16,
    reserved1: u16,
    reserved2: u16,
    reserved3: u16,
    pwsz_val: *const u16,
    _pad: usize,
}

#[repr(C)]
struct IPropertyStoreVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_count: usize,
    get_at: usize,
    get_value: usize,
    set_value: unsafe extern "system" fn(*mut c_void, *const PropertyKey, *const PropVariant) -> i32,
    commit: unsafe extern "system" fn(*mut c_void) -> i32,
}

#[repr(C)]
struct IPropertyStore {
    vtbl: *const IPropertyStoreVtbl,
}

type FnShGetPropertyStoreForWindow =
    unsafe extern "system" fn(HWND, *const Guid, *mut *mut c_void) -> i32;

const IID_IPROPERTY_STORE: Guid = Guid {
    data1: 0x886d_8eeb,
    data2: 0x8cf2,
    data3: 0x4446,
    data4: [0x8d, 0x02, 0xcd, 0xba, 0x1d, 0xbd, 0xcf, 0x99],
};

// System.AppUserModel.* format ID: {9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}
const FMTID_APP_USER_MODEL: Guid = Guid {
    data1: 0x9f4c_2855,
    data2: 0x9f79,
    data3: 0x4b39,
    data4: [0xa8, 0xd0, 0xe1, 0xd4, 0x2d, 0xe1, 0xd5, 0xf3],
};

const PKEY_AUMID: PropertyKey = PropertyKey { fmtid: FMTID_APP_USER_MODEL, pid: 5 };
const PKEY_RELAUNCH_CMD: PropertyKey = PropertyKey { fmtid: FMTID_APP_USER_MODEL, pid: 2 };
const PKEY_RELAUNCH_ICON: PropertyKey = PropertyKey { fmtid: FMTID_APP_USER_MODEL, pid: 3 };
const PKEY_RELAUNCH_NAME: PropertyKey = PropertyKey { fmtid: FMTID_APP_USER_MODEL, pid: 4 };
const VT_LPWSTR: u16 = 31;

/// Sets explicit Windows Taskbar AppUserModelID and Relaunch properties on `hwnd` so
/// Windows Explorer shows "Pin to taskbar" even when running as SYSTEM.
pub fn set_window_taskbar_identity(hwnd: HWND) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let exe_str = exe.to_string_lossy().to_string();
    let dll = to_wide_null("shell32.dll");
    let hmod = unsafe { LoadLibraryW(dll.as_ptr()) };
    if hmod.is_null() {
        return;
    }

    unsafe {
        if let Ok(cname) = CString::new("SHGetPropertyStoreForWindow") {
            if let Some(proc_fn) = GetProcAddress(hmod, cname.as_ptr() as *const u8) {
                let get_store: FnShGetPropertyStoreForWindow = {
                    let addr = proc_fn as usize;
                    std::mem::transmute_copy(&addr)
                };
                let mut store_ptr: *mut c_void = std::ptr::null_mut();
                if get_store(hwnd, &IID_IPROPERTY_STORE, &mut store_ptr) == 0 && !store_ptr.is_null()
                {
                    let store = store_ptr as *mut IPropertyStore;
                    let vtbl = &*(*store).vtbl;

                    let set_str = |key: &PropertyKey, val: &str| {
                        let w = to_wide_null(val);
                        let pv = PropVariant {
                            vt: VT_LPWSTR,
                            reserved1: 0,
                            reserved2: 0,
                            reserved3: 0,
                            pwsz_val: w.as_ptr(),
                            _pad: 0,
                        };
                        let _ = (vtbl.set_value)(store_ptr, key, &pv);
                    };

                    set_str(&PKEY_AUMID, "Albresky.AsusTufFanControl");
                    set_str(&PKEY_RELAUNCH_CMD, &format!("\"{exe_str}\""));
                    set_str(&PKEY_RELAUNCH_NAME, "ASUS TUF Fan Control");
                    set_str(&PKEY_RELAUNCH_ICON, &format!("{exe_str},0"));
                    let _ = (vtbl.commit)(store_ptr);
                    let _ = (vtbl.release)(store_ptr);
                }
            }
        }
        FreeLibrary(hmod);
    }
}
