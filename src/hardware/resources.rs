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
