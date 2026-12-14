use std::ffi::CString;

use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

use crate::hardware::resources::{extract_asus_winio, to_wide_null};

type FnInit = unsafe extern "C" fn() -> bool;
type FnVoid = unsafe extern "C" fn();
type FnSetIndex = unsafe extern "C" fn(u8);
type FnSetTestMode = unsafe extern "C" fn(i8);
type FnSetDuty = unsafe extern "C" fn(i16);
type FnGetInt = unsafe extern "C" fn() -> i32;
type FnGetUInt = unsafe extern "C" fn() -> u32;

pub struct AsusWinIoClient {
    hmod: HMODULE,
    shutdown: Option<FnVoid>,
    set_index: Option<FnSetIndex>,
    set_test_mode: Option<FnSetTestMode>,
    set_duty: Option<FnSetDuty>,
    fan_rpm: Option<FnGetInt>,
    cpu_temp: Option<FnGetUInt>,
    gpu_temp: Option<FnGetUInt>,
    ready: bool,
    manual_active: bool,
    pub restore_auto_on_exit: bool,
}

unsafe fn load_sym<T: Copy>(hmod: HMODULE, name: &str) -> Option<T> {
    debug_assert_eq!(std::mem::size_of::<T>(), std::mem::size_of::<usize>());
    let cname = CString::new(name).ok()?;
    let proc = GetProcAddress(hmod, cname.as_ptr() as *const u8)?;
    let addr = proc as usize;
    Some(std::mem::transmute_copy(&addr))
}

impl AsusWinIoClient {
    pub fn open(restore_auto_on_exit: bool) -> Self {
        let mut client = Self {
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
            restore_auto_on_exit,
        };

        let Ok(dll_path) = extract_asus_winio() else {
            return client;
        };

        let wide = to_wide_null(&dll_path.to_string_lossy());
        let hmod = unsafe { LoadLibraryW(wide.as_ptr()) };
        if hmod.is_null() {
            return client;
        }
        client.hmod = hmod;

        unsafe {
            let init: Option<FnInit> = load_sym(hmod, "InitializeWinIo");
            client.shutdown = load_sym(hmod, "ShutdownWinIo");
            client.set_index = load_sym(hmod, "HealthyTable_SetFanIndex");
            client.set_test_mode = load_sym(hmod, "HealthyTable_SetFanTestMode");
            client.set_duty = load_sym(hmod, "HealthyTable_SetFanPwmDuty");
            client.fan_rpm = load_sym(hmod, "HealthyTable_FanRPM");
            client.cpu_temp = load_sym(hmod, "Thermal_Read_Cpu_Temperature");
            client.gpu_temp = load_sym(hmod, "Thermal_Read_GpuTS1L_Temperature");

            if let Some(init_fn) = init {
                if init_fn() {
                    client.ready = true;
                }
            }
        }
        client
    }

    pub fn ready(&self) -> bool {
        self.ready
    }

    pub fn read_status(
        &self,
        cpu_idx: u8,
        gpu_idx: u8,
    ) -> (Option<u32>, Option<u32>, Option<u8>, Option<u8>) {
        if !self.ready {
            return (None, None, None, None);
        }
        let (Some(set_idx), Some(get_rpm)) = (self.set_index, self.fan_rpm) else {
            return (None, None, None, None);
        };

        unsafe {
            set_idx(cpu_idx);
            let c = get_rpm();
            set_idx(gpu_idx);
            let g = get_rpm();
            let tc = self.cpu_temp.map(|f| f()).unwrap_or(0);
            let tg = self.gpu_temp.map(|f| f()).unwrap_or(0);

            let cpu_rpm = if (0..15000).contains(&c) {
                Some(c as u32)
            } else {
                None
            };
            let gpu_rpm = if (0..15000).contains(&g) {
                Some(g as u32)
            } else {
                None
            };
            let cpu_t = if (1..130).contains(&tc) {
                Some(tc as u8)
            } else {
                None
            };
            let gpu_t = if (1..130).contains(&tg) {
                Some(tg as u8)
            } else {
                None
            };
            (cpu_rpm, gpu_rpm, cpu_t, gpu_t)
        }
    }

    pub fn set_manual_percent(&mut self, cpu_idx: u8, gpu_idx: u8, cpu_pct: u8, gpu_pct: u8) {
        if !self.ready {
            return;
        }
        let (Some(set_mode), Some(set_idx), Some(set_duty)) =
            (self.set_test_mode, self.set_index, self.set_duty)
        else {
            return;
        };

        let cpu_duty = ((cpu_pct.min(100) as f64) * 255.0 / 100.0).round() as i16;
        let gpu_duty = ((gpu_pct.min(100) as f64) * 255.0 / 100.0).round() as i16;

        unsafe {
            set_mode(1);
            set_idx(cpu_idx);
            set_duty(cpu_duty.clamp(0, 255));
            set_idx(gpu_idx);
            set_duty(gpu_duty.clamp(0, 255));
        }
        self.manual_active = true;
    }

    pub fn set_auto(&mut self) {
        if !self.ready {
            return;
        }
        if let Some(set_mode) = self.set_test_mode {
            unsafe {
                set_mode(0);
            }
        }
        self.manual_active = false;
    }
}

impl Drop for AsusWinIoClient {
    fn drop(&mut self) {
        if self.ready {
            if self.manual_active && self.restore_auto_on_exit {
                self.set_auto();
            }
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
