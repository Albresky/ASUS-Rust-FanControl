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

## 功能

<table width="100%">
  <tr>
    <td width="50%" align="center" valign="top">
      <img src="images/monitor.png" alt="实时监控与动态调度" width="100%" />
      <br />
      <sub><b>监控与操作模式</b>：实时 CPU/GPU 转速与示波器趋势；互斥四选一控制权（固件预设 / 手动 PWM / 温控曲线 / 7 节点动态调度）</sub>
    </td>
    <td width="50%" align="center" valign="top">
      <img src="images/cores.png" alt="多核热力监控" width="100%" />
      <br />
      <sub><b>多核热力</b>：Min–Max 温度包络带 + 每核热力矩阵（绝对温度 / 相对温差 ΔT）与峰值微条，支持双图联动与点击锁核</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center" valign="top">
      <img src="images/curve.png" alt="温控曲线手动编辑" width="100%" />
      <br />
      <sub><b>温控曲线 · 手动编辑</b>：支持 CPU+GPU 联动或独立双通道、图表直接拖拽节点、实时工作点标注与三档快捷预设</sub>
    </td>
    <td width="50%" align="center" valign="top">
      <img src="images/smart_optimizer.png" alt="温控曲线智能寻优" width="100%" />
      <br />
      <sub><b>温控曲线 · 智能寻优</b>：30s 风扇扫频标定 + 日常热学画像，启发式搜索静音 / 均衡 / 低温最优曲线并叠加对比</sub>
    </td>
  </tr>
  <tr>
    <td colspan="2" align="center" valign="top">
      <img src="images/settings.png" alt="温控算法与安全保护设置" width="50%" />
      <br />
      <sub><b>温控与安全设置</b>：滑动平滑、降温迟滞、非对称升降斜率、写入死区、占空比限幅、高温 Fail-Safe 满转与退出恢复 EC 自动控制；支持系统托盘驻留、双模式自动更新与中英双语</sub>
    </td>
  </tr>
</table>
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
