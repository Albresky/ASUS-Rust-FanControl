# 3 线程动态温度调度器实机验证与对比报告

## 1. 核心对比结论（静态联动 vs 静态解耦 vs 动态调度器）

| 策略方案 | S1 突刺 | S2 CPU持续 | S3 GPU持续 | S4 双烤 | 综合损失分 | 较基线降幅 |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| Round 0: 静态联动基线 (v0.2.1) | 111.35 | 178.85 | 57.19 | 125.82 | **473.20** | +0.0% |
| Round 1: 静态解耦最优 | 102.04 | 166.97 | 46.59 | 121.11 | **436.71** | -7.7% |
| **Dynamic: 3 线程动态温度调度器** | 64.19 | 149.87 | 37.90 | 113.61 | **365.57** | -22.7% |

## 2. 动态温度调度器分场景实测数据

| 场景 | CPU均值/P95/峰值 (°C) | CPU≥90°C | GPU均值/P95/峰值 (°C) | GPU功耗 (W) | CPU/GPU均值转速 (RPM) | 噪声指数 | 转速抖动 (RPM/s) | 评分 |
| :--- | :---: | ---: | :---: | ---: | :---: | ---: | ---: | ---: |
| S1_CPU_Burst | 83.5 / 95.0 / 95 | 46% | 54.3 / 55.0 / 55 | 16.5 | 4214 / 2439 | 15.0 | 278 | 64.19 |
| S2_CPU_Sustained | 93.1 / 95.0 / 95 | 94% | 56.0 / 57.0 / 58 | 15.1 | 4664 / 2597 | 21.0 | 121 | 149.87 |
| S3_GPU_Sustained | 90.5 / 95.0 / 95 | 64% | 69.1 / 74.0 / 74 | 85.3 | 4702 / 3780 | 26.4 | 307 | 37.90 |
| S4_Dual_Combined | 94.5 / 95.0 / 95 | 97% | 73.5 / 77.0 / 77 | 90.2 | 5064 / 4374 | 39.4 | 316 | 113.61 |

## 3. 各场景动态节点驻留分布

| 场景 | 采样点数 | 激活工况节点分布 | 热墙饱和触发占比 |
| :--- | ---: | :--- | ---: |
| S1_CPU_Burst | 36 | `BurstAbsorb` 28% / `CooldownDecay` 14% / `CpuSustained` 56% / `IdleSilent` 3% | 0% |
| S2_CPU_Sustained | 35 | `BurstAbsorb` 11% / `CooldownDecay` 6% / `CpuSustained` 83% | 63% |
| S3_GPU_Sustained | 34 | `BurstAbsorb` 9% / `CpuSustained` 3% / `DualHeatpipe` 50% / `GpuDominant` 38% | 32% |
| S4_Dual_Combined | 39 | `BurstAbsorb` 8% / `DualHeatpipe` 92% | 79% |

## 4. 动态调度路径迁移轨迹

| 时刻 (s) | 场景 | 调度路径 | 触发原因 |
| ---: | :--- | :--- | :--- |
| 9.3 | S1_CPU_Burst | `BurstAbsorb` → `IdleSilent` | idle CPU=60°C GPU=51°C |
| 10.0 | S1_CPU_Burst | `IdleSilent` → `BurstAbsorb` | burst CPU=92°C dT=+13.4/s hold=1.0s |
| 14.0 | S1_CPU_Burst | `BurstAbsorb` → `CooldownDecay` | cooldown slow=66/52°C |
| 15.8 | S1_CPU_Burst | `CooldownDecay` → `BurstAbsorb` | burst CPU=77°C dT=+3.4/s hold=2.5s |
| 17.3 | S1_CPU_Burst | `BurstAbsorb` → `CpuSustained` | cpu_sust burst=3.5s load=88% sat=false |
| 30.1 | S1_CPU_Burst | `CpuSustained` → `CooldownDecay` | cooldown slow=78/54°C |
| 31.6 | S1_CPU_Burst | `CooldownDecay` → `CpuSustained` | cpu_sust burst=11.4s load=98% sat=false |
| 52.3 | S2_CPU_Sustained | `CpuSustained` → `CooldownDecay` | cooldown slow=63/53°C |
| 53.8 | S2_CPU_Sustained | `CooldownDecay` → `BurstAbsorb` | burst CPU=95°C dT=+35.2/s hold=1.4s |
| 56.4 | S2_CPU_Sustained | `BurstAbsorb` → `CpuSustained` | cpu_sust burst=3.7s load=99% sat=false |
| 96.2 | S3_GPU_Sustained | `CpuSustained` → `BurstAbsorb` | burst CPU=79°C dT=+0.0/s hold=0.0s |
| 98.7 | S3_GPU_Sustained | `BurstAbsorb` → `GpuDominant` | gpu_dom GPU=95W/65°C |
| 108.2 | S3_GPU_Sustained | `GpuDominant` → `DualHeatpipe` | dual GPU=95W/71°C CPU_load=30%/95°C |
| 139.5 | S4_Dual_Combined | `DualHeatpipe` → `BurstAbsorb` | burst CPU=90°C dT=+0.0/s hold=0.0s |
| 141.0 | S4_Dual_Combined | `BurstAbsorb` → `DualHeatpipe` | dual GPU=94W/68°C CPU_load=93%/95°C |
