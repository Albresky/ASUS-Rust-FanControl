use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;

use crate::hardware::resources::to_wide_null;

const IOCTL_ATKACPI: u32 = 0x0022_240C;

/// FX506HM physical wiring: EC fan 1 (0x00110014) = CPU fan, EC fan 0 (0x00110013) = GPU fan
pub const DEVID_CPU_FAN_RPM: u32 = 0x0011_0014;
pub const DEVID_GPU_FAN_RPM: u32 = 0x0011_0013;
pub const DEVID_PERF_MODE: u32 = 0x0012_0075;

pub struct AtkAcpiClient {
    handle: HANDLE,
}

impl AtkAcpiClient {
    pub fn open() -> Self {
        let path = to_wide_null(r"\\.\ATKACPI");
        let handle = unsafe {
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
        let valid = if handle == INVALID_HANDLE_VALUE {
            std::ptr::null_mut()
        } else {
            handle
        };
        Self { handle: valid }
    }

    pub fn available(&self) -> bool {
        !self.handle.is_null() && self.handle != INVALID_HANDLE_VALUE
    }

    pub fn dsts(&self, dev_id: u32) -> Option<u32> {
        if !self.available() {
            return None;
        }
        let mut in_buf = [0u8; 12];
        in_buf[0..4].copy_from_slice(b"DSTS");
        in_buf[4] = 4;
        in_buf[8..12].copy_from_slice(&dev_id.to_le_bytes());

        let mut out_buf = [0u8; 16];
        let mut returned: u32 = 0;

        let ok = unsafe {
            DeviceIoControl(
                self.handle,
                IOCTL_ATKACPI,
                in_buf.as_ptr() as *const _,
                in_buf.len() as u32,
                out_buf.as_mut_ptr() as *mut _,
                out_buf.len() as u32,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return None;
        }
        Some(u32::from_le_bytes([
            out_buf[0], out_buf[1], out_buf[2], out_buf[3],
        ]))
    }

    pub fn devs(&self, dev_id: u32, value: u32) -> bool {
        if !self.available() {
            return false;
        }
        let mut in_buf = [0u8; 16];
        in_buf[0..4].copy_from_slice(b"DEVS");
        in_buf[4] = 8;
        in_buf[8..12].copy_from_slice(&dev_id.to_le_bytes());
        in_buf[12..16].copy_from_slice(&value.to_le_bytes());

        let mut out_buf = [0u8; 16];
        let mut returned: u32 = 0;

        let ok = unsafe {
            DeviceIoControl(
                self.handle,
                IOCTL_ATKACPI,
                in_buf.as_ptr() as *const _,
                in_buf.len() as u32,
                out_buf.as_mut_ptr() as *mut _,
                out_buf.len() as u32,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        ok != 0
    }

    pub fn read_status(&self) -> (Option<u32>, Option<u32>, Option<u32>) {
        let cpu_rpm = self.dsts(DEVID_CPU_FAN_RPM).map(|v| (v & 0xFFFF) * 100);
        let gpu_rpm = self.dsts(DEVID_GPU_FAN_RPM).map(|v| (v & 0xFFFF) * 100);
        let mode = self.dsts(DEVID_PERF_MODE).map(|v| v & 0xFFFF);
        (cpu_rpm, gpu_rpm, mode)
    }
}

impl Drop for AtkAcpiClient {
    fn drop(&mut self) {
        if self.available() {
            unsafe {
                CloseHandle(self.handle);
            }
            self.handle = std::ptr::null_mut();
        }
    }
}
