use std::ffi::{c_void, CString, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows_sys::Win32::Foundation::{
    CloseHandle, FreeLibrary, FILETIME, GENERIC_READ, GENERIC_WRITE, HANDLE, HMODULE,
    INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Threading::GetSystemTimes;

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

unsafe fn load_sym<T: Copy>(hmod: HMODULE, name: &str) -> Option<T> {
    let cname = CString::new(name).ok()?;
    let proc = GetProcAddress(hmod, cname.as_ptr() as *const u8)?;
    let addr = proc as usize;
    Some(std::mem::transmute_copy(&addr))
}

// --- AsusWinIO64 ---
type FnInit = unsafe extern "C" fn() -> bool;
type FnVoid = unsafe extern "C" fn();
type FnSetIndex = unsafe extern "C" fn(u8);
type FnSetTestMode = unsafe extern "C" fn(i8);
type FnSetDuty = unsafe extern "C" fn(i16);
type FnGetInt = unsafe extern "C" fn() -> i32;
type FnGetUInt = unsafe extern "C" fn() -> u32;

pub struct WinIo {
    hmod: HMODULE,
    shutdown: Option<FnVoid>,
    set_index: Option<FnSetIndex>,
    set_test_mode: Option<FnSetTestMode>,
    set_duty: Option<FnSetDuty>,
    fan_rpm: Option<FnGetInt>,
    cpu_temp: Option<FnGetUInt>,
    gpu_temp: Option<FnGetUInt>,
    pub ready: bool,
    manual_active: bool,
}

unsafe impl Send for WinIo {}

impl WinIo {
    pub fn open(dll_path: &Path) -> Self {
        let mut s = Self {
            hmod: std::ptr::null_mut(),
            shutdown: None,
            set_index: None,
            set_test_mode: None,
            set_duty: None,
            fan_rpm: None,
            cpu_temp: None,
            gpu_temp: None,
            ready: false,
            manual_active: false,
        };
        let wide = to_wide_null(&dll_path.to_string_lossy());
        let hmod = unsafe { LoadLibraryW(wide.as_ptr()) };
        if hmod.is_null() {
            return s;
        }
        s.hmod = hmod;
        unsafe {
            let init: Option<FnInit> = load_sym(hmod, "InitializeWinIo");
            s.shutdown = load_sym(hmod, "ShutdownWinIo");
            s.set_index = load_sym(hmod, "HealthyTable_SetFanIndex");
            s.set_test_mode = load_sym(hmod, "HealthyTable_SetFanTestMode");
            s.set_duty = load_sym(hmod, "HealthyTable_SetFanPwmDuty");
            s.fan_rpm = load_sym(hmod, "HealthyTable_FanRPM");
            s.cpu_temp = load_sym(hmod, "Thermal_Read_Cpu_Temperature");
            s.gpu_temp = load_sym(hmod, "Thermal_Read_GpuTS1L_Temperature");
            if let Some(f) = init {
                if f() {
                    s.ready = true;
                }
            }
        }
        s
    }

    pub fn read(&self) -> (Option<u32>, Option<u32>, Option<u8>, Option<u8>) {
        if !self.ready {
            return (None, None, None, None);
        }
        let (Some(si), Some(rpm)) = (self.set_index, self.fan_rpm) else {
            return (None, None, None, None);
        };
        unsafe {
            si(1); // FX506HM CPU fan = 1
            let c = rpm();
            si(0); // FX506HM GPU fan = 0
            let g = rpm();
            let tc = self.cpu_temp.map(|f| f()).unwrap_or(0);
            let tg = self.gpu_temp.map(|f| f()).unwrap_or(0);
            (
                (0..15000).contains(&c).then_some(c as u32),
                (0..15000).contains(&g).then_some(g as u32),
                (1..130).contains(&tc).then_some(tc as u8),
                (1..130).contains(&tg).then_some(tg as u8),
            )
        }
    }

    pub fn set_pwm(&mut self, cpu_pct: u8, gpu_pct: u8) {
        if !self.ready {
            return;
        }
        let (Some(sm), Some(si), Some(sd)) = (self.set_test_mode, self.set_index, self.set_duty)
        else {
            return;
        };
        let cd = ((cpu_pct.min(100) as f64) * 255.0 / 100.0).round() as i16;
        let gd = ((gpu_pct.min(100) as f64) * 255.0 / 100.0).round() as i16;
        unsafe {
            sm(1);
            si(1);
            sd(cd.clamp(0, 255));
            si(0);
            sd(gd.clamp(0, 255));
        }
        self.manual_active = true;
    }

    pub fn set_auto(&mut self) {
        if !self.ready {
            return;
        }
        if let Some(sm) = self.set_test_mode {
            unsafe {
                sm(0);
            }
        }
        self.manual_active = false;
    }
}

impl Drop for WinIo {
    fn drop(&mut self) {
        if self.ready {
            if self.manual_active {
                self.set_auto();
            }
            if let Some(sh) = self.shutdown {
                unsafe {
                    sh();
                }
            }
            self.ready = false;
        }
        if !self.hmod.is_null() {
            unsafe {
                FreeLibrary(self.hmod);
            }
        }
    }
}

// --- ATKACPI fallback ---
pub struct AtkAcpi {
    handle: HANDLE,
}

unsafe impl Send for AtkAcpi {}

impl AtkAcpi {
    pub fn open() -> Self {
        let path = to_wide_null(r"\\.\ATKACPI");
        let h = unsafe {
            CreateFileW(
                path.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        Self {
            handle: if h == INVALID_HANDLE_VALUE {
                std::ptr::null_mut()
            } else {
                h
            },
        }
    }

    pub fn dsts(&self, dev_id: u32) -> Option<u32> {
        if self.handle.is_null() {
            return None;
        }
        let mut in_buf = [0u8; 12];
        in_buf[0..4].copy_from_slice(b"DSTS");
        in_buf[4] = 4;
        in_buf[8..12].copy_from_slice(&dev_id.to_le_bytes());
        let mut out_buf = [0u8; 16];
        let mut ret = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                self.handle,
                0x0022_240C,
                in_buf.as_ptr() as *const _,
                12,
                out_buf.as_mut_ptr() as *mut _,
                16,
                &mut ret,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            None
        } else {
            Some(u32::from_le_bytes([
                out_buf[0], out_buf[1], out_buf[2], out_buf[3],
            ]))
        }
    }

    pub fn read_rpm(&self) -> (Option<u32>, Option<u32>) {
        let c = self.dsts(0x0011_0014).map(|v| (v & 0xFFFF) * 100);
        let g = self.dsts(0x0011_0013).map(|v| (v & 0xFFFF) * 100);
        (c, g)
    }
}

impl Drop for AtkAcpi {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

// --- NVML ---
type FnNvmlInit = unsafe extern "C" fn() -> i32;
type FnNvmlShutdown = unsafe extern "C" fn() -> i32;
type FnGetHandle = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
type FnGetTemp = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;
type FnGetPower = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;

pub struct Nvml {
    hmod: HMODULE,
    dev: *mut c_void,
    shutdown: Option<FnNvmlShutdown>,
    get_temp: Option<FnGetTemp>,
    get_power: Option<FnGetPower>,
    pub ready: bool,
}

unsafe impl Send for Nvml {}

impl Nvml {
    pub fn open() -> Self {
        let mut s = Self {
            hmod: std::ptr::null_mut(),
            dev: std::ptr::null_mut(),
            shutdown: None,
            get_temp: None,
            get_power: None,
            ready: false,
        };
        for p in [
            r"C:\Windows\System32\nvml.dll",
            r"C:\Program Files\NVIDIA Corporation\NVSMI\nvml.dll",
        ] {
            if !Path::new(p).exists() {
                continue;
            }
            let w = to_wide_null(p);
            let h = unsafe { LoadLibraryW(w.as_ptr()) };
            if !h.is_null() {
                s.hmod = h;
                break;
            }
        }
        if s.hmod.is_null() {
            return s;
        }
        unsafe {
            let init: Option<FnNvmlInit> = load_sym(s.hmod, "nvmlInit_v2");
            s.shutdown = load_sym(s.hmod, "nvmlShutdown");
            let gh: Option<FnGetHandle> = load_sym(s.hmod, "nvmlDeviceGetHandleByIndex_v2");
            s.get_temp = load_sym(s.hmod, "nvmlDeviceGetTemperature");
            s.get_power = load_sym(s.hmod, "nvmlDeviceGetPowerUsage");
            if let (Some(i), Some(g)) = (init, gh) {
                if i() == 0 {
                    let mut d = std::ptr::null_mut();
                    if g(0, &mut d) == 0 && !d.is_null() {
                        s.dev = d;
                        s.ready = true;
                    }
                }
            }
        }
        s
    }

    pub fn gpu_temp(&self) -> Option<u8> {
        if !self.ready {
            return None;
        }
        let mut t = 0u32;
        if unsafe { (self.get_temp?)(self.dev, 0, &mut t) } == 0 && (1..130).contains(&t) {
            Some(t as u8)
        } else {
            None
        }
    }

    pub fn gpu_power_w(&self) -> f32 {
        if !self.ready {
            return 0.0;
        }
        let Some(f) = self.get_power else {
            return 0.0;
        };
        let mut mw = 0u32;
        if unsafe { f(self.dev, &mut mw) } == 0 {
            mw as f32 / 1000.0
        } else {
            0.0
        }
    }
}

impl Drop for Nvml {
    fn drop(&mut self) {
        if self.ready {
            if let Some(sh) = self.shutdown {
                unsafe {
                    sh();
                }
            }
        }
        if !self.hmod.is_null() {
            unsafe {
                FreeLibrary(self.hmod);
            }
        }
    }
}

pub struct CpuLoad {
    prev_idle: u64,
    prev_total: u64,
    init: bool,
}

impl CpuLoad {
    pub fn new() -> Self {
        Self {
            prev_idle: 0,
            prev_total: 0,
            init: false,
        }
    }

    pub fn sample(&mut self) -> f32 {
        let mut idle = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut kern = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut user = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        if unsafe { GetSystemTimes(&mut idle, &mut kern, &mut user) } == 0 {
            return 0.0;
        }
        let u = |ft: FILETIME| ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
        let i = u(idle);
        let t = u(kern).saturating_add(u(user));
        if !self.init {
            self.prev_idle = i;
            self.prev_total = t;
            self.init = true;
            return 0.0;
        }
        let di = i.saturating_sub(self.prev_idle);
        let dt = t.saturating_sub(self.prev_total);
        self.prev_idle = i;
        self.prev_total = t;
        if dt == 0 {
            0.0
        } else {
            (dt.saturating_sub(di) as f64 / dt as f64 * 100.0).clamp(0.0, 100.0) as f32
        }
    }
}
