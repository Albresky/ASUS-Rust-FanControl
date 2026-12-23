# 适配硬件与底层原理 / Supported Hardware & Architecture

## 已实机验证机型 (Verified Hardware)

- **ASUS TUF Gaming F15 (`FX506HM`)** — Intel Core i7-11800H + NVIDIA GeForce RTX 3060 Laptop GPU
- EC 风扇物理通道映射：CPU 风扇 `index = 1`，GPU 风扇 `index = 0`

## 底层硬件接口 (Low-Level Interfaces)

- **`\\.\ATKACPI` (`IOCTL 0x0022240C`)**：读取双风扇 RPM 并切换主板 BIOS/EC 性能预设（Silent / Performance / Turbo）
- **`AsusWinIO64.dll`**：内嵌于程序并在启动时通过内嵌 `PsExec64.exe` 自动提权至 `SYSTEM` 账户以打开 `\\.\AsusSAIO` 驱动，接管 EC PWM 占空比实现 0–100% 手动、温控曲线与动态调度控制
- **`nvml.dll`**：优先直读 NVIDIA GPU 核心温度、实时功耗（W）与设备型号
- **`ntdll!NtQuerySystemInformation`**：零驱动采集各物理核心实时利用率，并结合硅片热耦合模型锚定 EC 封装温度以支持多核热力监控
- **安全保障**：程序退出、更新重启或触发高温 Fail-Safe 时自动恢复 EC 控制权或强制 100% 满转，避免风扇停转风险
