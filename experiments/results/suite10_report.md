# 10 种典型场景（按日常出现频率优先级）实机对比验证报告

## 1. 核心总结

- **频率加权综合损失分（贴近日常真实体验）**：静态基线 `1044.91` → 动态调度器 **`782.58`** (**-25.1%**)
- **10 场景等权综合损失分**：静态基线 `1064.25` → 动态调度器 **`835.68`** (**-21.5%**)
- **胜率**：动态调度器在 **9/10** 个场景中优于静态联动基线

## 2. 10 场景逐项对比（按频率优先级 P01 → P10）

| 优先级场景 | 权重 | 静态基线评分 | 动态调度评分 | 降幅 | 噪声对比 (Base→Dyn) | 抖动对比 (RPM/s) | CPU均值 (Base→Dyn) | GPU均值/功耗 |
| :--- | ---: | ---: | ---: | ---: | :---: | :---: | :---: | :---: |
| P01_Idle_Desktop (桌面待机/文档阅读) | 1.50 | 95.07 | **78.26** | -17.7% | 30.8 → 13.5 | 319 → 493 | 68.3°C → 81.3°C | 60.9°C (17W) |
| P02_Web_MicroSpikes (网页浏览/办公微突刺) | 1.45 | 91.08 | **58.02** | -36.3% | 27.2 → 8.2 | 249 → 297 | 74.4°C → 80.7°C | 58.8°C (16W) |
| P03_Video_LightGPU (在线视频/轻量GPU加速) | 1.30 | 85.42 | **48.79** | -42.9% | 29.3 → 9.8 | 257 → 189 | 75.5°C → 82.7°C | 59.2°C (19W) |
| P04_IDE_Compile_Bursts (IDE增量编译波峰) | 1.20 | 121.17 | **59.35** | -51.0% | 56.8 → 12.1 | 274 → 229 | 84.4°C → 82.1°C | 58.6°C (16W) |
| P05_Esports_Game (网游电竞(CPU+GPU中载)) | 1.05 | 133.96 | **100.79** | -24.8% | 76.1 → 29.3 | 190 → 524 | 94.5°C → 91.7°C | 68.8°C (66W) |
| P06_AAA_Gaming (3A大作(GPU满载+CPU中载)) | 0.95 | 65.06 | **62.50** | -3.9% | 64.1 → 33.9 | 197 → 583 | 93.4°C → 94.2°C | 74.6°C (88W) |
| P07_Heavy_CPU_Build (大型编译/纯CPU满载) | 0.85 | 190.07 | **163.38** | -14.0% | 79.2 → 23.6 | 184 → 591 | 94.8°C → 94.8°C | 64.2°C (19W) |
| P08_AI_GPU_Compute (本地AI/纯GPU满载计算) | 0.70 | 49.49 | **58.64** | +18.5% | 45.4 → 32.7 | 198 → 397 | 84.5°C → 91.3°C | 74.1°C (88W) |
| P09_Step_Load_Cooldown (突加双烤后骤停冷却) | 0.60 | 109.69 | **94.57** | -13.8% | 58.3 → 36.2 | 231 → 324 | 87.8°C → 87.3°C | 72.1°C (59W) |
| P10_Extreme_Dual_Burn (极端双烤压力测试) | 0.40 | 123.24 | **111.38** | -9.6% | 68.2 → 39.0 | 209 → 340 | 93.8°C → 93.7°C | 74.8°C (87W) |

## 3. 动态调度器各场景工况节点驻留与热饱和分布

| 优先级场景 | CPU/GPU均值转速 (RPM) | 激活工况节点分布 | 热墙饱和占比 |
| :--- | :---: | :--- | ---: |
| P01_Idle_Desktop | 4210 / 2701 | `BurstAbsorb` 60% / `CooldownDecay` 37% / `GpuDominant` 3% | 0% |
| P02_Web_MicroSpikes | 3885 / 2341 | `BurstAbsorb` 41% / `CooldownDecay` 31% / `CpuSustained` 28% | 0% |
| P03_Video_LightGPU | 4091 / 2308 | `BurstAbsorb` 76% / `CooldownDecay` 24% | 0% |
| P04_IDE_Compile_Bursts | 4165 / 2372 | `BurstAbsorb` 20% / `CooldownDecay` 37% / `CpuSustained` 43% | 0% |
| P05_Esports_Game | 4699 / 3804 | `CooldownDecay` 10% / `DualHeatpipe` 90% | 53% |
| P06_AAA_Gaming | 4702 / 4291 | `BurstAbsorb` 7% / `DualHeatpipe` 67% / `GpuDominant` 27% | 63% |
| P07_Heavy_CPU_Build | 4764 / 3022 | `BurstAbsorb` 9% / `CpuSustained` 88% / `DualHeatpipe` 3% | 61% |
| P08_AI_GPU_Compute | 4632 / 4219 | `CooldownDecay` 6% / `CpuSustained` 3% / `DualHeatpipe` 68% / `GpuDominant` 23% | 42% |
| P09_Step_Load_Cooldown | 4771 / 4219 | `BurstAbsorb` 17% / `CooldownDecay` 14% / `CpuSustained` 11% / `DualHeatpipe` 58% | 33% |
| P10_Extreme_Dual_Burn | 4895 / 4402 | `CooldownDecay` 6% / `DualHeatpipe` 94% | 58% |

## 4. 关键调度路径迁移记录（共 50 次）

| 时刻 (s) | 场景 | 调度路径 | 触发原因 |
| ---: | :--- | :--- | :--- |
| 15.3 | P01_Idle_Desktop | `GpuDominant` → `BurstAbsorb` | burst CPU=92°C dT=+0.0/s hold=0.0s |
| 16.8 | P01_Idle_Desktop | `BurstAbsorb` → `CooldownDecay` | cooldown slow=90/61°C |
| 19.3 | P01_Idle_Desktop | `CooldownDecay` → `BurstAbsorb` | burst CPU=79°C dT=+0.6/s hold=0.0s |
| 20.8 | P01_Idle_Desktop | `BurstAbsorb` → `CooldownDecay` | cooldown slow=87/61°C |
| 22.5 | P01_Idle_Desktop | `CooldownDecay` → `BurstAbsorb` | burst CPU=82°C dT=+4.6/s hold=0.0s |
| 28.5 | P01_Idle_Desktop | `BurstAbsorb` → `CooldownDecay` | cooldown slow=85/61°C |
| 30.0 | P01_Idle_Desktop | `CooldownDecay` → `BurstAbsorb` | burst CPU=93°C dT=+5.7/s hold=0.0s |
| 32.0 | P01_Idle_Desktop | `BurstAbsorb` → `CooldownDecay` | cooldown slow=85/60°C |
| 34.8 | P01_Idle_Desktop | `CooldownDecay` → `BurstAbsorb` | burst CPU=92°C dT=+7.5/s hold=0.0s |
| 51.3 | P02_Web_MicroSpikes | `CooldownDecay` → `BurstAbsorb` | burst CPU=88°C dT=+9.7/s hold=1.0s |
| 52.8 | P02_Web_MicroSpikes | `BurstAbsorb` → `CooldownDecay` | cooldown slow=66/58°C |
| 54.3 | P02_Web_MicroSpikes | `CooldownDecay` → `BurstAbsorb` | burst CPU=89°C dT=+8.3/s hold=1.0s |
| 59.1 | P02_Web_MicroSpikes | `BurstAbsorb` → `CpuSustained` | cpu_sust burst=4.6s load=50% sat=false |
| 62.6 | P02_Web_MicroSpikes | `CpuSustained` → `BurstAbsorb` | burst CPU=68°C dT=-5.2/s hold=4.8s |
| 64.1 | P02_Web_MicroSpikes | `BurstAbsorb` → `CpuSustained` | cpu_sust burst=5.7s load=34% sat=false |
| 65.6 | P02_Web_MicroSpikes | `CpuSustained` → `CooldownDecay` | cooldown slow=74/59°C |
| 67.9 | P02_Web_MicroSpikes | `CooldownDecay` → `BurstAbsorb` | burst CPU=95°C dT=+9.0/s hold=3.1s |
| 69.4 | P02_Web_MicroSpikes | `BurstAbsorb` → `CooldownDecay` | cooldown slow=75/59°C |
| 88.4 | P03_Video_LightGPU | `BurstAbsorb` → `CooldownDecay` | cooldown slow=87/59°C |
| 89.9 | P03_Video_LightGPU | `CooldownDecay` → `BurstAbsorb` | burst CPU=80°C dT=-2.0/s hold=0.0s |
| 94.1 | P03_Video_LightGPU | `BurstAbsorb` → `CooldownDecay` | cooldown slow=85/59°C |
| 95.6 | P03_Video_LightGPU | `CooldownDecay` → `BurstAbsorb` | burst CPU=80°C dT=+0.4/s hold=0.0s |
| 100.9 | P03_Video_LightGPU | `BurstAbsorb` → `CooldownDecay` | cooldown slow=84/59°C |
| 103.4 | P03_Video_LightGPU | `CooldownDecay` → `BurstAbsorb` | burst CPU=92°C dT=+7.6/s hold=0.0s |
| 118.4 | P04_IDE_Compile_Bursts | `BurstAbsorb` → `CooldownDecay` | cooldown slow=75/57°C |
| 119.9 | P04_IDE_Compile_Bursts | `CooldownDecay` → `BurstAbsorb` | burst CPU=75°C dT=+0.0/s hold=1.0s |
| 121.9 | P04_IDE_Compile_Bursts | `BurstAbsorb` → `CpuSustained` | cpu_sust burst=3.3s load=21% sat=false |
| 124.7 | P04_IDE_Compile_Bursts | `CpuSustained` → `CooldownDecay` | cooldown slow=79/58°C |
| 126.5 | P04_IDE_Compile_Bursts | `CooldownDecay` → `CpuSustained` | cpu_sust burst=3.5s load=72% sat=false |
| 130.2 | P04_IDE_Compile_Bursts | `CpuSustained` → `CooldownDecay` | cooldown slow=79/58°C |
| 133.2 | P04_IDE_Compile_Bursts | `CooldownDecay` → `BurstAbsorb` | burst CPU=92°C dT=+8.4/s hold=2.9s |
| 134.7 | P04_IDE_Compile_Bursts | `BurstAbsorb` → `CpuSustained` | cpu_sust burst=3.9s load=99% sat=false |
| 137.5 | P04_IDE_Compile_Bursts | `CpuSustained` → `CooldownDecay` | cooldown slow=80/59°C |
| 154.5 | P05_Esports_Game | `CooldownDecay` → `DualHeatpipe` | dual GPU=71W/65°C CPU_load=67%/94°C |
| 187.8 | P06_AAA_Gaming | `DualHeatpipe` → `BurstAbsorb` | burst CPU=84°C dT=+0.0/s hold=0.0s |
| 189.3 | P06_AAA_Gaming | `BurstAbsorb` → `GpuDominant` | gpu_dom GPU=95W/71°C |
| 194.3 | P06_AAA_Gaming | `GpuDominant` → `DualHeatpipe` | dual GPU=95W/75°C CPU_load=41%/95°C |
| 222.8 | P07_Heavy_CPU_Build | `DualHeatpipe` → `BurstAbsorb` | burst CPU=91°C dT=+0.0/s hold=0.0s |
| 224.3 | P07_Heavy_CPU_Build | `BurstAbsorb` → `CpuSustained` | cpu_sust burst=1.0s load=98% sat=false |
| 257.2 | P08_AI_GPU_Compute | `CpuSustained` → `CooldownDecay` | cooldown slow=67/63°C |
| 258.7 | P08_AI_GPU_Compute | `CooldownDecay` → `GpuDominant` | gpu_dom GPU=69W/69°C |
| 263.4 | P08_AI_GPU_Compute | `GpuDominant` → `DualHeatpipe` | dual GPU=95W/74°C CPU_load=34%/95°C |
| 291.7 | P09_Step_Load_Cooldown | `DualHeatpipe` → `BurstAbsorb` | burst CPU=79°C dT=+0.0/s hold=0.0s |
| 293.5 | P09_Step_Load_Cooldown | `BurstAbsorb` → `DualHeatpipe` | dual GPU=95W/74°C CPU_load=91%/95°C |
| 306.8 | P09_Step_Load_Cooldown | `DualHeatpipe` → `CpuSustained` | cpu_sust burst=7.9s load=13% sat=true |
