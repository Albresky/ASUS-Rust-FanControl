use std::ffi::{c_void, CString, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scenario {
    // Original 4-scenario quick suite
    CpuBurst,
    CpuSustained,
    GpuSustained,
    DualCombined,

    // 10-scenario priority-ordered real-world suite (highest frequency -> lowest frequency)
    P01IdleDesktop,
    P02WebMicroSpikes,
    P03VideoLightGpu,
    P04IdeCompileBursts,
    P05EsportsCpuGpu,
    P06AaaGamingGpuHeavy,
    P07HeavyBuildCpuSustained,
    P08AiGpuCompute,
    P09StepLoadCooldown,
    P10ExtremeDualBurn,
}

impl Scenario {
    pub const ALL: [Scenario; 4] = [
        Scenario::CpuBurst,
        Scenario::CpuSustained,
        Scenario::GpuSustained,
        Scenario::DualCombined,
    ];

    /// 10 typical scenarios ordered strictly by real-world daily occurrence frequency
    pub const SUITE10: [Scenario; 10] = [
        Scenario::P01IdleDesktop,
        Scenario::P02WebMicroSpikes,
        Scenario::P03VideoLightGpu,
        Scenario::P04IdeCompileBursts,
        Scenario::P05EsportsCpuGpu,
        Scenario::P06AaaGamingGpuHeavy,
        Scenario::P07HeavyBuildCpuSustained,
        Scenario::P08AiGpuCompute,
        Scenario::P09StepLoadCooldown,
        Scenario::P10ExtremeDualBurn,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Scenario::CpuBurst => "S1_CPU_Burst",
            Scenario::CpuSustained => "S2_CPU_Sustained",
            Scenario::GpuSustained => "S3_GPU_Sustained",
            Scenario::DualCombined => "S4_Dual_Combined",
            Scenario::P01IdleDesktop => "P01_Idle_Desktop",
            Scenario::P02WebMicroSpikes => "P02_Web_MicroSpikes",
            Scenario::P03VideoLightGpu => "P03_Video_LightGPU",
            Scenario::P04IdeCompileBursts => "P04_IDE_Compile_Bursts",
            Scenario::P05EsportsCpuGpu => "P05_Esports_Game",
            Scenario::P06AaaGamingGpuHeavy => "P06_AAA_Gaming",
            Scenario::P07HeavyBuildCpuSustained => "P07_Heavy_CPU_Build",
            Scenario::P08AiGpuCompute => "P08_AI_GPU_Compute",
            Scenario::P09StepLoadCooldown => "P09_Step_Load_Cooldown",
            Scenario::P10ExtremeDualBurn => "P10_Extreme_Dual_Burn",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Scenario::P01IdleDesktop => "桌面待机/文档阅读",
            Scenario::P02WebMicroSpikes => "网页浏览/办公微突刺",
            Scenario::P03VideoLightGpu => "在线视频/轻量GPU加速",
            Scenario::P04IdeCompileBursts => "IDE增量编译波峰",
            Scenario::P05EsportsCpuGpu => "网游电竞(CPU+GPU中载)",
            Scenario::P06AaaGamingGpuHeavy => "3A大作(GPU满载+CPU中载)",
            Scenario::P07HeavyBuildCpuSustained => "大型编译/纯CPU满载",
            Scenario::P08AiGpuCompute => "本地AI/纯GPU满载计算",
            Scenario::P09StepLoadCooldown => "突加双烤后骤停冷却",
            Scenario::P10ExtremeDualBurn => "极端双烤压力测试",
            _ => self.name(),
        }
    }

    /// Frequency priority weight for weighted daily-experience score
    pub fn priority_weight(self) -> f64 {
        match self {
            Scenario::P01IdleDesktop => 1.50,
            Scenario::P02WebMicroSpikes => 1.45,
            Scenario::P03VideoLightGpu => 1.30,
            Scenario::P04IdeCompileBursts => 1.20,
            Scenario::P05EsportsCpuGpu => 1.05,
            Scenario::P06AaaGamingGpuHeavy => 0.95,
            Scenario::P07HeavyBuildCpuSustained => 0.85,
            Scenario::P08AiGpuCompute => 0.70,
            Scenario::P09StepLoadCooldown => 0.60,
            Scenario::P10ExtremeDualBurn => 0.40,
            _ => 1.0,
        }
    }

    pub fn duration_secs(self) -> u64 {
        match self {
            Scenario::CpuBurst
            | Scenario::CpuSustained
            | Scenario::GpuSustained
            | Scenario::DualCombined => 24,
            Scenario::P09StepLoadCooldown => 24, // 12s heavy dual + 12s sudden idle cooldown
            _ => 20,
        }
    }
}

pub struct ActiveWorkload {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl ActiveWorkload {
    pub fn start(scenario: Scenario) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let mut threads = Vec::new();
        let cores = thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(8);

        match scenario {
            Scenario::CpuBurst | Scenario::P04IdeCompileBursts => {
                // 3.0s full-core burst / 4.0s idle cycle
                let n = cores.saturating_sub(1).max(2);
                for tid in 0..n {
                    let s = Arc::clone(&stop);
                    threads.push(thread::spawn(move || cpu_periodic_worker(s, tid, 7.0, 3.0)));
                }
            }
            Scenario::CpuSustained | Scenario::P07HeavyBuildCpuSustained => {
                let n = cores.saturating_sub(1).max(2);
                for tid in 0..n {
                    let s = Arc::clone(&stop);
                    threads.push(thread::spawn(move || cpu_sustained_worker(s, tid)));
                }
            }
            Scenario::GpuSustained | Scenario::P08AiGpuCompute => {
                let s = Arc::clone(&stop);
                threads.push(thread::spawn(move || gpu_opencl_worker(s, 0, 1.0, 0.0)));
            }
            Scenario::DualCombined | Scenario::P10ExtremeDualBurn => {
                let n = ((cores * 3) / 4).max(2);
                for tid in 0..n {
                    let s = Arc::clone(&stop);
                    threads.push(thread::spawn(move || cpu_sustained_worker(s, tid)));
                }
                let s = Arc::clone(&stop);
                threads.push(thread::spawn(move || gpu_opencl_worker(s, 0, 1.0, 0.0)));
            }
            Scenario::P01IdleDesktop => {
                // Pure idle desktop: no synthetic load threads
            }
            Scenario::P02WebMicroSpikes => {
                // Frequent 0.9s micro-bursts every 4.0s on ~45% cores (JS/tab/office spikes)
                let n = (cores / 2).max(2);
                for tid in 0..n {
                    let s = Arc::clone(&stop);
                    threads.push(thread::spawn(move || cpu_periodic_worker(s, tid, 4.0, 0.9)));
                }
            }
            Scenario::P03VideoLightGpu => {
                // Light 15% CPU + light periodic GPU decode/shader (~25-35W)
                let n = (cores / 6).max(2);
                for tid in 0..n {
                    let s = Arc::clone(&stop);
                    threads.push(thread::spawn(move || cpu_periodic_worker(s, tid, 0.4, 0.12)));
                }
                let s = Arc::clone(&stop);
                threads.push(thread::spawn(move || gpu_opencl_worker(s, 85, 0.25, 0.0)));
            }
            Scenario::P05EsportsCpuGpu => {
                // Esports: ~50% CPU + ~60% GPU (~55-65W)
                let n = (cores / 2).max(2);
                for tid in 0..n {
                    let s = Arc::clone(&stop);
                    threads.push(thread::spawn(move || cpu_sustained_worker(s, tid)));
                }
                let s = Arc::clone(&stop);
                threads.push(thread::spawn(move || gpu_opencl_worker(s, 28, 0.65, 0.0)));
            }
            Scenario::P06AaaGamingGpuHeavy => {
                // AAA Gaming: ~25% CPU + 100% RTX 3060 (~85-95W)
                let n = (cores / 4).max(2);
                for tid in 0..n {
                    let s = Arc::clone(&stop);
                    threads.push(thread::spawn(move || cpu_sustained_worker(s, tid)));
                }
                let s = Arc::clone(&stop);
                threads.push(thread::spawn(move || gpu_opencl_worker(s, 0, 1.0, 0.0)));
            }
            Scenario::P09StepLoadCooldown => {
                // 12s heavy dual burn followed by 12s abrupt stop -> tests CooldownDecay
                let n = ((cores * 3) / 4).max(2);
                for tid in 0..n {
                    let s = Arc::clone(&stop);
                    threads.push(thread::spawn(move || cpu_timed_worker(s, tid, 12.0)));
                }
                let s = Arc::clone(&stop);
                threads.push(thread::spawn(move || gpu_opencl_worker(s, 0, 1.0, 12.0)));
            }
        }

        Self { stop, threads }
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for h in self.threads.drain(..) {
            let _ = h.join();
        }
    }
}

impl Drop for ActiveWorkload {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for h in self.threads.drain(..) {
            let _ = h.join();
        }
    }
}

fn cpu_sustained_worker(stop: Arc<AtomicBool>, seed: usize) {
    let mut x = 1.000_001_f64 + (seed as f64) * 0.0013;
    let mut y = 0.999_997_f64;
    while !stop.load(Ordering::Relaxed) {
        for _ in 0..200_000 {
            x = x.mul_add(1.000_000_1, y * 0.999_999_7);
            y = y.mul_add(0.999_999_3, (x.sin() * 0.0001).abs());
            if x > 1e12 {
                x = 1.000_001;
            }
        }
        std::hint::black_box((x, y));
    }
}

fn cpu_timed_worker(stop: Arc<AtomicBool>, seed: usize, active_secs: f64) {
    let mut x = 1.000_001_f64 + (seed as f64) * 0.0013;
    let mut y = 0.999_997_f64;
    let start = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        if start.elapsed().as_secs_f64() < active_secs {
            for _ in 0..150_000 {
                x = x.mul_add(1.000_000_1, y * 0.999_999_7);
                y = y.mul_add(0.999_999_3, (x.sin() * 0.0001).abs());
                if x > 1e12 {
                    x = 1.000_001;
                }
            }
            std::hint::black_box((x, y));
        } else {
            thread::sleep(Duration::from_millis(80));
        }
    }
}

fn cpu_periodic_worker(stop: Arc<AtomicBool>, seed: usize, period_s: f64, active_s: f64) {
    let mut x = 1.000_001_f64 + (seed as f64) * 0.0017;
    let mut y = 0.999_993_f64;
    let start = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        let phase = start.elapsed().as_secs_f64() % period_s;
        if phase < active_s {
            for _ in 0..80_000 {
                x = x.mul_add(1.000_000_1, y * 0.999_999_7);
                y = y.mul_add(0.999_999_3, (x.cos() * 0.0001).abs());
                if x > 1e12 {
                    x = 1.000_001;
                }
            }
            std::hint::black_box((x, y));
        } else {
            thread::sleep(Duration::from_millis(40));
        }
    }
}

// --- Zero-dependency OpenCL 1.2 dynamic FMA GPU stress worker (RTX 3060) ---
type ClPlatformId = *mut c_void;
type ClDeviceId = *mut c_void;
type ClContext = *mut c_void;
type ClCommandQueue = *mut c_void;
type ClMem = *mut c_void;
type ClProgram = *mut c_void;
type ClKernel = *mut c_void;

type FnGetPlatformIds = unsafe extern "system" fn(u32, *mut ClPlatformId, *mut u32) -> i32;
type FnGetPlatformInfo =
    unsafe extern "system" fn(ClPlatformId, u32, usize, *mut c_void, *mut usize) -> i32;
type FnGetDeviceIds =
    unsafe extern "system" fn(ClPlatformId, u64, u32, *mut ClDeviceId, *mut u32) -> i32;
type FnCreateContext = unsafe extern "system" fn(
    *const isize,
    u32,
    *const ClDeviceId,
    *const c_void,
    *mut c_void,
    *mut i32,
) -> ClContext;
type FnCreateQueue =
    unsafe extern "system" fn(ClContext, ClDeviceId, u64, *mut i32) -> ClCommandQueue;
type FnCreateBuffer =
    unsafe extern "system" fn(ClContext, u64, usize, *mut c_void, *mut i32) -> ClMem;
type FnCreateProgram = unsafe extern "system" fn(
    ClContext,
    u32,
    *const *const i8,
    *const usize,
    *mut i32,
) -> ClProgram;
type FnBuildProgram = unsafe extern "system" fn(
    ClProgram,
    u32,
    *const ClDeviceId,
    *const i8,
    *const c_void,
    *mut c_void,
) -> i32;
type FnCreateKernel = unsafe extern "system" fn(ClProgram, *const i8, *mut i32) -> ClKernel;
type FnSetKernelArg = unsafe extern "system" fn(ClKernel, u32, usize, *const c_void) -> i32;
type FnEnqueueNdRange = unsafe extern "system" fn(
    ClCommandQueue,
    ClKernel,
    u32,
    *const usize,
    *const usize,
    *const usize,
    u32,
    *const *mut c_void,
    *mut *mut c_void,
) -> i32;
type FnFinish = unsafe extern "system" fn(ClCommandQueue) -> i32;
type FnRelease = unsafe extern "system" fn(*mut c_void) -> i32;

unsafe fn cl_sym<T: Copy>(h: HMODULE, name: &str) -> Option<T> {
    let c = CString::new(name).ok()?;
    let p = GetProcAddress(h, c.as_ptr() as *const u8)?;
    let addr = p as usize;
    Some(std::mem::transmute_copy(&addr))
}

/// OpenCL RTX 3060 GPU worker with configurable inter-dispatch sleep (duty control)
/// and optional active_limit_secs (0.0 = unlimited).
fn gpu_opencl_worker(
    stop: Arc<AtomicBool>,
    sleep_between_ms: u64,
    work_scale: f32,
    active_limit_secs: f64,
) {
    let w: Vec<u16> = OsStr::new("OpenCL.dll")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let hmod = unsafe { LoadLibraryW(w.as_ptr()) };
    if hmod.is_null() {
        return;
    }

    unsafe {
        let Some(get_platforms): Option<FnGetPlatformIds> = cl_sym(hmod, "clGetPlatformIDs") else {
            FreeLibrary(hmod);
            return;
        };
        let get_plat_info: Option<FnGetPlatformInfo> = cl_sym(hmod, "clGetPlatformInfo");
        let Some(get_devices): Option<FnGetDeviceIds> = cl_sym(hmod, "clGetDeviceIDs") else {
            FreeLibrary(hmod);
            return;
        };
        let Some(create_ctx): Option<FnCreateContext> = cl_sym(hmod, "clCreateContext") else {
            FreeLibrary(hmod);
            return;
        };
        let Some(create_q): Option<FnCreateQueue> = cl_sym(hmod, "clCreateCommandQueue") else {
            FreeLibrary(hmod);
            return;
        };
        let Some(create_buf): Option<FnCreateBuffer> = cl_sym(hmod, "clCreateBuffer") else {
            FreeLibrary(hmod);
            return;
        };
        let Some(create_prog): Option<FnCreateProgram> = cl_sym(hmod, "clCreateProgramWithSource")
        else {
            FreeLibrary(hmod);
            return;
        };
        let Some(build_prog): Option<FnBuildProgram> = cl_sym(hmod, "clBuildProgram") else {
            FreeLibrary(hmod);
            return;
        };
        let Some(create_kern): Option<FnCreateKernel> = cl_sym(hmod, "clCreateKernel") else {
            FreeLibrary(hmod);
            return;
        };
        let Some(set_arg): Option<FnSetKernelArg> = cl_sym(hmod, "clSetKernelArg") else {
            FreeLibrary(hmod);
            return;
        };
        let Some(enqueue): Option<FnEnqueueNdRange> = cl_sym(hmod, "clEnqueueNDRangeKernel") else {
            FreeLibrary(hmod);
            return;
        };
        let Some(finish): Option<FnFinish> = cl_sym(hmod, "clFinish") else {
            FreeLibrary(hmod);
            return;
        };
        let rel_kern: Option<FnRelease> = cl_sym(hmod, "clReleaseKernel");
        let rel_prog: Option<FnRelease> = cl_sym(hmod, "clReleaseProgram");
        let rel_mem: Option<FnRelease> = cl_sym(hmod, "clReleaseMemObject");
        let rel_q: Option<FnRelease> = cl_sym(hmod, "clReleaseCommandQueue");
        let rel_ctx: Option<FnRelease> = cl_sym(hmod, "clReleaseContext");

        let mut platforms = [std::ptr::null_mut(); 8];
        let mut num_p = 0u32;
        if get_platforms(8, platforms.as_mut_ptr(), &mut num_p) != 0 || num_p == 0 {
            FreeLibrary(hmod);
            return;
        }

        let mut chosen_dev: ClDeviceId = std::ptr::null_mut();
        let mut fallback_dev: ClDeviceId = std::ptr::null_mut();
        for &plat in &platforms[..(num_p as usize).min(8)] {
            let mut devs = [std::ptr::null_mut(); 4];
            let mut num_d = 0u32;
            if get_devices(plat, 4, 4, devs.as_mut_ptr(), &mut num_d) == 0 && num_d > 0 {
                if fallback_dev.is_null() {
                    fallback_dev = devs[0];
                }
                if let Some(gpi) = get_plat_info {
                    let mut buf = [0u8; 128];
                    let mut len = 0usize;
                    if gpi(plat, 0x0902, buf.len(), buf.as_mut_ptr() as *mut c_void, &mut len) == 0
                    {
                        let name = String::from_utf8_lossy(&buf[..len.min(buf.len())])
                            .to_ascii_lowercase();
                        if name.contains("nvidia") {
                            chosen_dev = devs[0];
                            break;
                        }
                    }
                }
            }
        }
        if chosen_dev.is_null() {
            chosen_dev = fallback_dev;
        }
        if chosen_dev.is_null() {
            FreeLibrary(hmod);
            return;
        }

        let mut err = 0i32;
        let ctx = create_ctx(
            std::ptr::null(),
            1,
            &chosen_dev,
            std::ptr::null(),
            std::ptr::null_mut(),
            &mut err,
        );
        if ctx.is_null() || err != 0 {
            FreeLibrary(hmod);
            return;
        }
        let queue = create_q(ctx, chosen_dev, 0, &mut err);
        let n_elems: usize = ((524_288.0 * work_scale.clamp(0.15, 1.0)) as usize).max(65_536);
        let buf = create_buf(ctx, 1, n_elems * 16, std::ptr::null_mut(), &mut err);

        let src = CString::new(
            r#"
            __kernel void fma_burn(__global float4* out, float seed) {
                int id = get_global_id(0);
                float4 a = (float4)(seed + (float)id * 0.0001f, 1.13f, 0.87f, 1.07f);
                float4 b = (float4)(0.9997f, 1.0003f, 0.9999f, 1.0001f);
                float4 c = (float4)(0.0002f, -0.0001f, 0.0003f, -0.0002f);
                for (int i = 0; i < 4096; i++) {
                    a = fma(a, b, c);
                    b = fma(b, (float4)(0.99999f), (float4)(0.00001f));
                }
                out[id] = a;
            }
            "#,
        )
        .unwrap();
        let src_ptr = src.as_ptr();
        let prog = create_prog(ctx, 1, &src_ptr, std::ptr::null(), &mut err);
        if build_prog(
            prog,
            1,
            &chosen_dev,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
        ) == 0
        {
            let kname = CString::new("fma_burn").unwrap();
            let kernel = create_kern(prog, kname.as_ptr(), &mut err);
            if !kernel.is_null() && err == 0 {
                let mut seed = 1.0f32;
                let global = n_elems;
                let start = Instant::now();
                while !stop.load(Ordering::Relaxed) {
                    if active_limit_secs > 0.0 && start.elapsed().as_secs_f64() >= active_limit_secs {
                        thread::sleep(Duration::from_millis(80));
                        continue;
                    }
                    set_arg(
                        kernel,
                        0,
                        std::mem::size_of::<ClMem>(),
                        &buf as *const _ as *const c_void,
                    );
                    set_arg(
                        kernel,
                        1,
                        std::mem::size_of::<f32>(),
                        &seed as *const _ as *const c_void,
                    );
                    if enqueue(
                        queue,
                        kernel,
                        1,
                        std::ptr::null(),
                        &global,
                        std::ptr::null(),
                        0,
                        std::ptr::null(),
                        std::ptr::null_mut(),
                    ) != 0
                    {
                        break;
                    }
                    finish(queue);
                    seed = (seed + 0.013) % 10.0;
                    if sleep_between_ms > 0 {
                        thread::sleep(Duration::from_millis(sleep_between_ms));
                    }
                }
                if let Some(rk) = rel_kern {
                    rk(kernel);
                }
            }
        }
        if let Some(rp) = rel_prog {
            rp(prog);
        }
        if let Some(rm) = rel_mem {
            rm(buf);
        }
        if let Some(rq) = rel_q {
            rq(queue);
        }
        if let Some(rc) = rel_ctx {
            rc(ctx);
        }
        FreeLibrary(hmod);
    }
}
