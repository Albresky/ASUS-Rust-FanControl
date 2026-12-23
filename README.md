<div align="center">
  <img src="assets/logo.svg" alt="ASUS TUF Fan Control Logo" width="112" height="112" />
  <h1>ASUS TUF Fan Control</h1>
  <p>基于 Rust 原生 Win32 / GDI+ 打造的华硕笔记本风扇控制与实时温控工具</p>
  <p>
    <img src="https://img.shields.io/badge/Rust-1.100%2B-orange?logo=rust" alt="Rust" />
    <img src="https://img.shields.io/badge/Platform-Windows%20x64-0078D6?logo=windows" alt="Windows x64" />
    <img src="https://img.shields.io/badge/RAM-~4.5%20MB-22C55E" alt="RAM" />
    <img src="https://img.shields.io/badge/Version-v0.2.4-E58E1A" alt="Version" />
    <a href="https://github.com/Albresky"><img src="https://img.shields.io/badge/Author-Albresky-2D5BE3?logo=github" alt="Author Albresky" /></a>
  </p>
</div>

**简体中文** | [English](README.en-US.md)

---

## 下载安装

- **最新稳定版**：[GitHub Releases](https://github.com/Albresky/ASUS-Rust-FanControl/releases/latest)

---

## 界面预览

<table width="100%">
  <tr>
    <td width="50%" align="center">
      <img src="images/monitor.png" alt="实时监控与模式切换" width="100%" />
      <br />
      <sub>实时监控与互斥操作模式</sub>
    </td>
    <td width="50%" align="center">
      <img src="images/curve.png" alt="交互式温控曲线编辑器" width="100%" />
      <br />
      <sub>交互式温控曲线编辑器</sub>
    </td>
  </tr>
</table>

---

## 核心特性

- **极致轻量**：纯原生 Rust + Win32 + GDI/GDI+ 双缓冲渲染，内存仅占 **4.5 MB**，不加载 OpenGL 驱动、不唤醒独显 **3 MB**
- **互斥四选一风扇控制权**：在「固件预设（安静 / 性能 / 增强）」、「手动控制」、「温控曲线」与「动态调度」之间严格互斥切换，杜绝 EC 与软件策略冲突
- **多线程动态温度调度器**：独立路由线程实时感知 CPU/GPU 温度、温升斜率、负载与 GPU 功耗，在 7 个工况节点（静默待机 / 突刺吸收 / CPU 持续 / GPU 主导 / 双烤协同 / 余热卸载 / 安全保护）间无扰动平滑切换，内置热墙饱和抑制，10 场景实测综合收益提升 25.1%
- **两套完整温控方案**：支持 **CPU+GPU 联动** 与 **CPU / GPU 独立双通道** 温控曲线，支持图表直接拖拽节点、滑动平均滤波、降温迟滞、非对称斜率限制、写入死区与高温 Fail-Safe 强制满转保护
- **智能温控曲线寻优**：内置 30 秒风扇硬件扫频标定（起转死区 / 峰值转速 / 声学拐点）+ 日常无感热学画像（空载底温 / P90 高载 / 功耗负载），通过启发式多目标算法一键生成静音 / 均衡 / 低温最优曲线并支持新旧曲线对比
- **高精度实时温度示波器与多核热力监控**：抗锯齿细折线、多档时间窗、悬停十字准星与 0s 端点跟随；新增独立「多核热力」双层联动页面（Min–Max 包络带 + 绝对温度/相对温差热力矩阵 + 实时峰值微条 + 核心温差 ΔT 诊断）
- **标准安装包、系统托盘与双模式自动更新**：提供 Inno Setup 安装包与绿色单文件双形态；支持关闭隐藏至系统托盘（右键 `显示 GUI / 退出`）；内置零依赖 WinHTTP + SHA-256 自动更新器（支持提示手动更新与后台静默暂存、下次启动自动替换）
---

## 适配硬件与底层原理

- **已实机验证机型**：ASUS TUF Gaming F15 (`FX506HM`，i7-11800H + RTX 3060)
- **底层接口**：
  - `\\.\ATKACPI` (`IOCTL 0x0022240C`)：读取风扇转速并切换 BIOS/EC 性能预设
  - `AsusWinIO64.dll`（内嵌，启动时通过内嵌 `PsExec64.exe` 自动提权至 `SYSTEM`）：接管 EC PWM 占空比实现 0–100% 手动与曲线调速
  - `nvml.dll`：优先读取 NVIDIA GPU 核心温度、实时功耗与硬件型号

---

## 项目结构

```text
ASUS-Rust-FanControl/
├── Cargo.toml                  # Crate 配置与 LTO 体积优化
├── build.rs                    # 编译期嵌入图标/清单并注入版本、日期与工具链信息
├── build.ps1                   # 一键 Release 构建脚本
├── CHANGELOG.zh-CN.md          # 中文更新日志
├── CHANGELOG.en-US.md          # 英文更新日志
├── 3rdparty/                   # 第三方硬件底层组件（AsusWinIO64 / PsExec64）
├── assets/                     # 可编辑矢量徽标 (logo.svg)、多尺寸 fan.ico 与 manifest
├── i18n/                       # 多语言翻译资源 (zh-CN.toml / en-US.toml)
├── images/                     # README 预览截图
└── src/
    ├── main.rs                 # 入口、单实例互斥锁与 SYSTEM 自动提权
    ├── config/                 # TOML 配置模型、边界校验与持久化
    ├── core/                   # 互斥模式、温控曲线引擎、智能寻优算法与遥测环形缓冲
    ├── hardware/               # ATKACPI / AsusWinIO64 / NVML / Mock 与后台采集线程
    ├── i18n/                   # 编译期多语言与更新日志加载器
    └── ui/                     # 原生 Win32/GDI+ 画布引擎、主题与各业务视图
```

---

## 从源码构建

### 环境要求

- Windows 10 / 11 x64
- Rust 工具链（`stable-x86_64-pc-windows-gnu`）与 MinGW64 (`gcc` / `windres`)

### 构建与测试命令

```powershell
# 运行单元测试
cargo test --no-default-features

# 构建生产版 Release（输出 ASUS-TUF-Fan-Control-v0.2.1-windows-x86_64.exe）
.\build.ps1

# 离线仿真模式调试 UI（不访问真实 EC/ACPI）
cargo run --no-default-features -- --mock
```

---

## 致谢与免责声明

- 本工具直接操作主板 EC / ACPI 风扇寄存器，请合理配置温控曲线并保持「过热保护」与「退出恢复 EC 自动控制」开启
- 第三方组件 `AsusWinIO64.dll` 与 `PsExec64.exe` 版权归其原作者所有
