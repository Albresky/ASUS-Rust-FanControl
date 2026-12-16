use std::ffi::{c_void, CString};
use std::path::Path;

use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

use crate::hardware::resources::to_wide_null;

type FnNvmlInit = unsafe extern "C" fn() -> i32;
type FnNvmlShutdown = unsafe extern "C" fn() -> i32;
type FnGetHandleByIndex = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
type FnGetTemp = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;
type FnGetName = unsafe extern "C" fn(*mut c_void, *mut u8, u32) -> i32;
type FnGetPower = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;

pub struct NvmlClient {
    hmod: HMODULE,
    device: *mut c_void,
    shutdown: Option<FnNvmlShutdown>,
    get_temp: Option<FnGetTemp>,
    get_name: Option<FnGetName>,
    get_power: Option<FnGetPower>,
    ready: bool,
}

unsafe fn load_sym<T: Copy>(hmod: HMODULE, name: &str) -> Option<T> {
    debug_assert_eq!(std::mem::size_of::<T>(), std::mem::size_of::<usize>());
    let cname = CString::new(name).ok()?;
    let proc = GetProcAddress(hmod, cname.as_ptr() as *const u8)?;
    let addr = proc as usize;
    Some(std::mem::transmute_copy(&addr))
}

impl NvmlClient {
    pub fn open() -> Self {
        let mut client = Self {
            hmod: std::ptr::null_mut(),
            device: std::ptr::null_mut(),
            shutdown: None,
            get_temp: None,
            get_name: None,
            get_power: None,
            ready: false,
        };

        let candidates = [
            r"C:\Windows\System32\nvml.dll",
            r"C:\Program Files\NVIDIA Corporation\NVSMI\nvml.dll",
        ];

        for path in candidates {
            if !Path::new(path).exists() {
                continue;
            }
            let wide = to_wide_null(path);
            let hmod = unsafe { LoadLibraryW(wide.as_ptr()) };
            if !hmod.is_null() {
                client.hmod = hmod;
                break;
            }
        }

        if client.hmod.is_null() {
            return client;
        }

        unsafe {
            let init: Option<FnNvmlInit> = load_sym(client.hmod, "nvmlInit_v2");
            client.shutdown = load_sym(client.hmod, "nvmlShutdown");
            let get_dev: Option<FnGetHandleByIndex> =
                load_sym(client.hmod, "nvmlDeviceGetHandleByIndex_v2");
            client.get_temp = load_sym(client.hmod, "nvmlDeviceGetTemperature");
            client.get_name = load_sym(client.hmod, "nvmlDeviceGetName");
            client.get_power = load_sym(client.hmod, "nvmlDeviceGetPowerUsage");

            if let (Some(init_fn), Some(get_dev_fn), Some(_)) = (init, get_dev, client.get_temp) {
                if init_fn() == 0 {
                    let mut dev: *mut c_void = std::ptr::null_mut();
                    if get_dev_fn(0, &mut dev) == 0 && !dev.is_null() {
                        client.device = dev;
                        client.ready = true;
                    }
                }
            }
        }
        client
    }

    pub fn ready(&self) -> bool {
        self.ready
    }

    pub fn read_gpu_temp(&self) -> Option<u8> {
        if !self.ready {
            return None;
        }
        let get_temp = self.get_temp?;
        let mut temp: u32 = 0;
        let rc = unsafe { get_temp(self.device, 0, &mut temp) };
        if rc == 0 && (1..130).contains(&temp) {
            Some(temp as u8)
        } else {
            None
        }
    }

    /// Returns GPU board power draw in Watts (NVML returns milliwatts).
    pub fn read_gpu_power_w(&self) -> Option<f32> {
        if !self.ready {
            return None;
        }
        let get_power = self.get_power?;
        let mut mw: u32 = 0;
        let rc = unsafe { get_power(self.device, &mut mw) };
        if rc == 0 && mw > 0 && mw < 500_000 {
            Some(mw as f32 / 1000.0)
        } else {
            None
        }
    }

    pub fn read_gpu_name(&self) -> Option<String> {
        if !self.ready {
            return None;
        }
        let get_name = self.get_name?;
        let mut buf = [0u8; 96];
        let rc = unsafe { get_name(self.device, buf.as_mut_ptr(), buf.len() as u32) };
        if rc == 0 {
            let nul = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            let s = String::from_utf8_lossy(&buf[..nul]).trim().to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
        None
    }
}

impl Drop for NvmlClient {
    fn drop(&mut self) {
        if self.ready {
            if let Some(shutdown) = self.shutdown {
                unsafe {
                    shutdown();
                }
            }
            self.ready = false;
        }
        if !self.hmod.is_null() {
            unsafe {
                FreeLibrary(self.hmod);
            }
            self.hmod = std::ptr::null_mut();
        }
    }
}
