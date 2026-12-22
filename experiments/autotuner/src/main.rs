mod controller;
mod hardware;
mod scheduler;
mod tuner;
mod workloads;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use controller::{DualControllerParams, DualFanController};
use hardware::{AtkAcpi, CpuLoad, Nvml, WinIo};
use scheduler::{DynamicSampleRow, DynamicThermalScheduler, TransitionEvent};
use tuner::{
    evaluate_scenario, propose_next_params, render_markdown_report, RoundEvaluation, SampleRow,
    ScenarioMetrics,
};
use workloads::{ActiveWorkload, Scenario};

struct Logger {
    file: File,
}

impl Logger {
    fn new(path: &Path) -> Self {
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(path)
            .expect("open log");
        Self { file }
    }

    fn log(&mut self, msg: &str) {
        println!("{}", msg);
        let _ = writeln!(self.file, "{}", msg);
        let _ = self.file.flush();
    }
}

fn parse_args() -> (String, PathBuf, PathBuf, usize) {
    let args: Vec<String> = std::env::args().collect();
    let mut mode = "autotune".to_string();
    let mut dll = PathBuf::from(r"..\..\3rdparty\asus\AsusWinIO64.dll");
    let mut out = PathBuf::from(r"..\results");
    let mut num_rounds = 4usize;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--mode" if i + 1 < args.len() => {
                mode = args[i + 1].clone();
                i += 2;
            }
            "--dll" if i + 1 < args.len() => {
                dll = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--out" if i + 1 < args.len() => {
                out = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--rounds" if i + 1 < args.len() => {
                num_rounds = args[i + 1].parse().unwrap_or(4).clamp(2, 6);
                i += 2;
            }
            _ => i += 1,
        }
    }
    (mode, dll, out, num_rounds)
}

fn sample_sensors(
    winio: &WinIo,
    atk: &AtkAcpi,
    nvml: &Nvml,
    cpu_load: &mut CpuLoad,
) -> (u8, u8, u32, u32, f32, f32) {
    let (w_crpm, w_grpm, w_ctemp, w_gtemp) = winio.read();
    let (a_crpm, a_grpm) = if w_crpm.is_none() || w_grpm.is_none() {
        atk.read_rpm()
    } else {
        (None, None)
    };
    let cpu_rpm = w_crpm.or(a_crpm).unwrap_or(0);
    let gpu_rpm = w_grpm.or(a_grpm).unwrap_or(0);
    let cpu_temp = w_ctemp.unwrap_or(50);
    let gpu_temp = nvml.gpu_temp().or(w_gtemp).unwrap_or(45);
    let load = cpu_load.sample();
    let gpu_w = nvml.gpu_power_w();
    (cpu_temp, gpu_temp, cpu_rpm, gpu_rpm, load, gpu_w)
}

fn cooldown_normalize(
    winio: &mut WinIo,
    atk: &AtkAcpi,
    nvml: &Nvml,
    cpu_load: &mut CpuLoad,
    logger: &mut Logger,
) {
    winio.set_pwm(75, 75);
    for _ in 0..8 {
        thread::sleep(Duration::from_secs(1));
        let (ct, gt, _, _, _, _) = sample_sensors(winio, atk, nvml, cpu_load);
        if ct <= 58 && gt <= 52 {
            break;
        }
    }
    winio.set_pwm(30, 30);
    thread::sleep(Duration::from_secs(5));
    let (ct, gt, cr, gr, _, gw) = sample_sensors(winio, atk, nvml, cpu_load);
    logger.log(&format!(
        "  [Cooldown done] CPU={}°C GPU={}°C ({:.1}W) RPM={}/{}",
        ct, gt, gw, cr, gr
    ));
}

fn run_dynamic_mode(dll_path: &Path, out_dir: &Path) {
    fs::create_dir_all(out_dir).expect("create output dir");
    let mut logger = Logger::new(&out_dir.join("dynamic_run.log"));

    logger.log("=== ASUS FX506HM 3-Thread Dynamic Thermal Scheduler Experiment ===");
    logger.log(&format!("DLL: {}", dll_path.display()));
    logger.log(&format!("OUT: {}", out_dir.display()));

    let winio = Arc::new(Mutex::new(WinIo::open(dll_path)));
    let atk = Arc::new(Mutex::new(AtkAcpi::open()));
    let nvml = Arc::new(Mutex::new(Nvml::open()));

    let (w_ok, n_ok) = (winio.lock().unwrap().ready, nvml.lock().unwrap().ready);
    logger.log(&format!("Hardware status: WinIO={}, NVML={}", w_ok, n_ok));
    if !w_ok {
        logger.log("FATAL: WinIO is not ready! Must run as SYSTEM via PsExec64.exe -s.");
        std::process::exit(2);
    }

    let scheduler =
        DynamicThermalScheduler::start(Arc::clone(&winio), Arc::clone(&atk), Arc::clone(&nvml));
    // Wait briefly for telemetry thread to initialize
    thread::sleep(Duration::from_millis(500));
    let f0 = scheduler.latest_features();
    logger.log(&format!(
        "Initial sensors (Thread-1 Telemetry): CPU={}°C ({} RPM), GPU={}°C ({} RPM, {:.1}W)",
        f0.cpu_temp, f0.cpu_rpm, f0.gpu_temp, f0.gpu_rpm, f0.gpu_power_w
    ));

    let mut scenario_metrics: Vec<ScenarioMetrics> = Vec::new();
    let mut dummy_load = CpuLoad::new();
    let _ = dummy_load.sample();

    for &scenario in &Scenario::ALL {
        // Cooldown between scenarios (scheduler Actuator is paused while recording=false)
        {
            let mut wg = winio.lock().unwrap();
            let ag = atk.lock().unwrap();
            let ng = nvml.lock().unwrap();
            cooldown_normalize(&mut wg, &ag, &ng, &mut dummy_load, &mut logger);
        }

        let dur_s = scenario.duration_secs();
        logger.log(&format!(
            "  >> Running {} ({}s) under 3-Thread Dynamic Thermal Scheduler...",
            scenario.name(),
            dur_s
        ));

        scheduler.begin_scenario(scenario.name());
        let workload = ActiveWorkload::start(scenario);
        thread::sleep(Duration::from_secs(dur_s));
        workload.stop();
        scheduler.end_scenario();

        let all_rows = scheduler.snapshot_trace();
        let sc_rows: Vec<SampleRow> = all_rows
            .iter()
            .filter(|r| r.scenario == scenario.name())
            .map(|r| SampleRow {
                elapsed_s: r.elapsed_s,
                scenario: r.scenario.clone(),
                cpu_temp: r.cpu_temp,
                gpu_temp: r.gpu_temp,
                cpu_rpm: r.cpu_rpm,
                gpu_rpm: r.gpu_rpm,
                cpu_pwm: r.cpu_pwm,
                gpu_pwm: r.gpu_pwm,
                cpu_load_pct: r.cpu_load_pct,
                gpu_power_w: r.gpu_power_w,
                cpu_eff_temp: r.cpu_t_fast,
                gpu_eff_temp: r.gpu_temp as f64,
            })
            .collect();

        let m = evaluate_scenario(scenario.name(), &sc_rows);
        // Count node occupancy in this scenario
        let mut node_counts: BTreeMap<String, usize> = BTreeMap::new();
        for r in all_rows.iter().filter(|r| r.scenario == scenario.name()) {
            *node_counts.entry(r.active_node.clone()).or_insert(0) += 1;
        }
        let node_str = node_counts
            .iter()
            .map(|(k, v)| format!("{}({})", k, v))
            .collect::<Vec<_>>()
            .join(", ");

        logger.log(&format!(
            "     [{}] CPU {:.1}/{:.1}/{}°C (>=90:{:.0}%) | GPU {:.1}/{:.1}/{}°C ({:.1}W) | RPM {:.0}/{:.0} | Noise {:.1} | Jitter {:.0} | Score {:.2} | Nodes: {}",
            m.scenario,
            m.cpu_mean,
            m.cpu_p95,
            m.cpu_max,
            m.cpu_throttle_pct,
            m.gpu_mean,
            m.gpu_p95,
            m.gpu_max,
            m.gpu_power_mean_w,
            m.cpu_rpm_mean,
            m.gpu_rpm_mean,
            m.acoustic_index,
            m.rpm_jitter_per_s,
            m.score,
            node_str
        ));
        scenario_metrics.push(m);
    }

    let full_trace = scheduler.snapshot_trace();
    let transitions = scheduler.snapshot_transitions();
    scheduler.stop();

    // Restore EC Auto cleanly
    winio.lock().unwrap().set_auto();

    // Write CSV trace
    let csv_path = out_dir.join("dynamic_scheduler_trace.csv");
    let mut csv = File::create(&csv_path).expect("create dynamic csv");
    writeln!(
        csv,
        "elapsed_s,scenario,active_node,prev_node,blend_alpha,transition_count,cpu_temp,gpu_temp,cpu_rpm,gpu_rpm,cpu_pwm,gpu_pwm,cpu_load_pct,gpu_power_w,cpu_t_fast,cpu_t_slow,cpu_dt_per_s,cpu_burst_s,cpu_saturated,reason"
    )
    .unwrap();
    for r in &full_trace {
        let safe_reason = r.reason.replace(',', ";");
        let _ = writeln!(
            csv,
            "{:.2},{},{},{},{:.2},{},{},{},{},{},{},{},{:.1},{:.1},{:.2},{:.2},{:.2},{:.2},{},{}",
            r.elapsed_s,
            r.scenario,
            r.active_node,
            r.prev_node,
            r.blend_alpha,
            r.transition_count,
            r.cpu_temp,
            r.gpu_temp,
            r.cpu_rpm,
            r.gpu_rpm,
            r.cpu_pwm,
            r.gpu_pwm,
            r.cpu_load_pct,
            r.gpu_power_w,
            r.cpu_t_fast,
            r.cpu_t_slow,
            r.cpu_dt_per_s,
            r.cpu_burst_s,
            r.cpu_saturated,
            safe_reason
        );
    }
    let _ = csv.flush();

    let total_score: f64 = scenario_metrics.iter().map(|s| s.score).sum();
    logger.log(&format!(
        "\n=== Dynamic Thermal Scheduler Complete | Total Score: {:.2} ===",
        total_score
    ));

    // Save summary JSON
    let summary_val = serde_json::json!({
        "name": "Dynamic_3Thread_RegimeScheduler",
        "total_score": total_score,
        "scenarios": scenario_metrics,
        "transitions": transitions,
    });
    let _ = fs::write(
        out_dir.join("dynamic_scheduler_summary.json"),
        serde_json::to_string_pretty(&summary_val).unwrap_or_default(),
    );

    // Load prior static baseline summary.json if present for direct comparison
    let prev_rounds: Vec<RoundEvaluation> = fs::read_to_string(out_dir.join("summary.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    let report = render_dynamic_report(&scenario_metrics, total_score, &full_trace, &transitions, &prev_rounds);
    let report_path = out_dir.join("dynamic_scheduler_report.md");
    let _ = fs::write(&report_path, report);
    logger.log(&format!("Report saved to: {}", report_path.display()));
    logger.log("EC restored to Auto mode.");
}

fn render_dynamic_report(
    metrics: &[ScenarioMetrics],
    total_score: f64,
    trace: &[DynamicSampleRow],
    transitions: &[TransitionEvent],
    prev_rounds: &[RoundEvaluation],
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# 3 线程动态温度调度器实机验证与对比报告\n");

    let r0 = prev_rounds.first();
    let r1 = prev_rounds.get(1);

    let _ = writeln!(out, "## 1. 核心对比结论（静态联动 vs 静态解耦 vs 动态调度器）\n");
    let _ = writeln!(
        out,
        "| 策略方案 | S1 突刺 | S2 CPU持续 | S3 GPU持续 | S4 双烤 | 综合损失分 | 较基线降幅 |"
    );
    let _ = writeln!(
        out,
        "| :--- | ---: | ---: | ---: | ---: | ---: | ---: |"
    );

    let fmt_row = |out: &mut String, label: &str, scs: &[ScenarioMetrics], tot: f64, base_tot: f64| {
        let s = |k: &str| {
            scs.iter()
                .find(|x| x.scenario == k)
                .map(|x| format!("{:.2}", x.score))
                .unwrap_or_else(|| "-".into())
        };
        let imp = if base_tot > 1e-6 {
            format!("{:+.1}%", (tot - base_tot) / base_tot * 100.0)
        } else {
            "-".into()
        };
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | **{:.2}** | {} |",
            label,
            s("S1_CPU_Burst"),
            s("S2_CPU_Sustained"),
            s("S3_GPU_Sustained"),
            s("S4_Dual_Combined"),
            tot,
            imp
        );
    };

    let base_tot = r0.map(|r| r.total_score).unwrap_or(total_score);
    if let Some(r) = r0 {
        fmt_row(&mut out, "Round 0: 静态联动基线 (v0.2.1)", &r.scenarios, r.total_score, base_tot);
    }
    if let Some(r) = r1 {
        fmt_row(&mut out, "Round 1: 静态解耦最优", &r.scenarios, r.total_score, base_tot);
    }
    fmt_row(&mut out, "**Dynamic: 3 线程动态温度调度器**", metrics, total_score, base_tot);

    let _ = writeln!(out, "\n## 2. 动态温度调度器分场景实测数据\n");
    let _ = writeln!(
        out,
        "| 场景 | CPU均值/P95/峰值 (°C) | CPU≥90°C | GPU均值/P95/峰值 (°C) | GPU功耗 (W) | CPU/GPU均值转速 (RPM) | 噪声指数 | 转速抖动 (RPM/s) | 评分 |"
    );
    let _ = writeln!(
        out,
        "| :--- | :---: | ---: | :---: | ---: | :---: | ---: | ---: | ---: |"
    );
    for sc in metrics {
        let _ = writeln!(
            out,
            "| {} | {:.1} / {:.1} / {} | {:.0}% | {:.1} / {:.1} / {} | {:.1} | {:.0} / {:.0} | {:.1} | {:.0} | {:.2} |",
            sc.scenario,
            sc.cpu_mean,
            sc.cpu_p95,
            sc.cpu_max,
            sc.cpu_throttle_pct,
            sc.gpu_mean,
            sc.gpu_p95,
            sc.gpu_max,
            sc.gpu_power_mean_w,
            sc.cpu_rpm_mean,
            sc.gpu_rpm_mean,
            sc.acoustic_index,
            sc.rpm_jitter_per_s,
            sc.score
        );
    }

    let _ = writeln!(out, "\n## 3. 各场景动态节点驻留分布\n");
    let _ = writeln!(out, "| 场景 | 采样点数 | 激活工况节点分布 | 热墙饱和触发占比 |");
    let _ = writeln!(out, "| :--- | ---: | :--- | ---: |");
    for sc in metrics {
        let rows: Vec<&DynamicSampleRow> = trace.iter().filter(|r| r.scenario == sc.scenario).collect();
        let n = rows.len().max(1);
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        let mut sat_cnt = 0usize;
        for r in &rows {
            *counts.entry(r.active_node.as_str()).or_insert(0) += 1;
            if r.cpu_saturated {
                sat_cnt += 1;
            }
        }
        let dist = counts
            .iter()
            .map(|(k, v)| format!("`{}` {:.0}%", k, *v as f64 / n as f64 * 100.0))
            .collect::<Vec<_>>()
            .join(" / ");
        let _ = writeln!(
            out,
            "| {} | {} | {} | {:.0}% |",
            sc.scenario,
            rows.len(),
            dist,
            sat_cnt as f64 / n as f64 * 100.0
        );
    }

    let _ = writeln!(out, "\n## 4. 动态调度路径迁移轨迹\n");
    let _ = writeln!(out, "| 时刻 (s) | 场景 | 调度路径 | 触发原因 |");
    let _ = writeln!(out, "| ---: | :--- | :--- | :--- |");
    for tr in transitions {
        let _ = writeln!(
            out,
            "| {:.1} | {} | `{}` → `{}` | {} |",
            tr.elapsed_s, tr.scenario, tr.from, tr.to, tr.reason
        );
    }

    out
}

fn cooldown_fast(
    winio: &mut WinIo,
    atk: &AtkAcpi,
    nvml: &Nvml,
    cpu_load: &mut CpuLoad,
    logger: &mut Logger,
) {
    let (ct0, gt0, _, _, _, _) = sample_sensors(winio, atk, nvml, cpu_load);
    if ct0 > 62 || gt0 > 55 {
        winio.set_pwm(72, 72);
        for _ in 0..5 {
            thread::sleep(Duration::from_secs(1));
            let (ct, gt, _, _, _, _) = sample_sensors(winio, atk, nvml, cpu_load);
            if ct <= 58 && gt <= 52 {
                break;
            }
        }
    }
    winio.set_pwm(25, 25);
    thread::sleep(Duration::from_secs(4));
    let (ct, gt, cr, gr, _, gw) = sample_sensors(winio, atk, nvml, cpu_load);
    logger.log(&format!(
        "  [Cooldown done] CPU={}°C GPU={}°C ({:.1}W) RPM={}/{}",
        ct, gt, gw, cr, gr
    ));
}

fn run_suite10_mode(dll_path: &Path, out_dir: &Path) {
    fs::create_dir_all(out_dir).expect("create output dir");
    let mut logger = Logger::new(&out_dir.join("suite10_run.log"));

    logger.log("=== ASUS FX506HM 10-Scenario Priority-Ordered Suite: Baseline vs 3-Thread Dynamic Scheduler ===");
    logger.log(&format!("DLL: {}", dll_path.display()));
    logger.log(&format!("OUT: {}", out_dir.display()));

    let winio = Arc::new(Mutex::new(WinIo::open(dll_path)));
    let atk = Arc::new(Mutex::new(AtkAcpi::open()));
    let nvml = Arc::new(Mutex::new(Nvml::open()));

    let (w_ok, n_ok) = (winio.lock().unwrap().ready, nvml.lock().unwrap().ready);
    logger.log(&format!("Hardware status: WinIO={}, NVML={}", w_ok, n_ok));
    if !w_ok {
        logger.log("FATAL: WinIO is not ready! Must run as SYSTEM via PsExec64.exe -s.");
        std::process::exit(2);
    }

    let mut cpu_load = CpuLoad::new();
    let _ = cpu_load.sample();

    // --- Pass A: Static Linked Baseline (v0.2.1) ---
    logger.log("\n========== Pass A: Baseline_Linked_v021 (10 Scenarios, P01 -> P10) ==========");
    let base_csv_path = out_dir.join("suite10_baseline.csv");
    let mut base_csv = File::create(&base_csv_path).expect("create suite10_baseline.csv");
    writeln!(
        base_csv,
        "elapsed_s,scenario,cpu_temp,gpu_temp,cpu_rpm,gpu_rpm,cpu_pwm,gpu_pwm,cpu_load_pct,gpu_power_w,cpu_eff_temp,gpu_eff_temp"
    )
    .unwrap();

    let mut base_ctrl = DualFanController::new(DualControllerParams::baseline_v021());
    let mut base_metrics: Vec<ScenarioMetrics> = Vec::new();
    let pass_a_start = Instant::now();

    for &sc in &Scenario::SUITE10 {
        {
            let mut wg = winio.lock().unwrap();
            let ag = atk.lock().unwrap();
            let ng = nvml.lock().unwrap();
            cooldown_fast(&mut wg, &ag, &ng, &mut cpu_load, &mut logger);
        }
        base_ctrl.reset();
        let dur_s = sc.duration_secs();
        logger.log(&format!(
            "  >> [Baseline] {} ({}, {}s)...",
            sc.name(),
            sc.label_zh(),
            dur_s
        ));

        let workload = ActiveWorkload::start(sc);
        let sc_start = Instant::now();
        let mut last_tick = Instant::now();
        let mut rows: Vec<SampleRow> = Vec::new();

        while sc_start.elapsed().as_secs_f64() < dur_s as f64 {
            let tick = Instant::now();
            let dt_s = last_tick.elapsed().as_secs_f64().clamp(0.1, 2.0);
            last_tick = tick;

            let (ct, gt, cr, gr, ld, gw) = {
                let wg = winio.lock().unwrap();
                let ag = atk.lock().unwrap();
                let ng = nvml.lock().unwrap();
                sample_sensors(&wg, &ag, &ng, &mut cpu_load)
            };

            let (mut cpwm, mut gpwm, ceff, geff) = base_ctrl.step(ct as f64, gt as f64, dt_s);
            if ct >= 98 || gt >= 92 {
                cpwm = 100;
                gpwm = 100;
            }
            winio.lock().unwrap().set_pwm(cpwm, gpwm);

            let row = SampleRow {
                elapsed_s: pass_a_start.elapsed().as_secs_f64(),
                scenario: sc.name().to_string(),
                cpu_temp: ct,
                gpu_temp: gt,
                cpu_rpm: cr,
                gpu_rpm: gr,
                cpu_pwm: cpwm,
                gpu_pwm: gpwm,
                cpu_load_pct: ld,
                gpu_power_w: gw,
                cpu_eff_temp: ceff,
                gpu_eff_temp: geff,
            };
            let _ = writeln!(
                base_csv,
                "{:.2},{},{},{},{},{},{},{},{:.1},{:.1},{:.2},{:.2}",
                row.elapsed_s,
                row.scenario,
                row.cpu_temp,
                row.gpu_temp,
                row.cpu_rpm,
                row.gpu_rpm,
                row.cpu_pwm,
                row.gpu_pwm,
                row.cpu_load_pct,
                row.gpu_power_w,
                row.cpu_eff_temp,
                row.gpu_eff_temp
            );
            rows.push(row);

            let spent = tick.elapsed();
            if spent < Duration::from_millis(500) {
                thread::sleep(Duration::from_millis(500) - spent);
            }
        }
        workload.stop();
        let _ = base_csv.flush();

        let m = evaluate_scenario(sc.name(), &rows);
        logger.log(&format!(
            "     [Base {}] CPU {:.1}/{:.1}/{}°C | GPU {:.1}/{:.1}/{}°C ({:.1}W) | RPM {:.0}/{:.0} | Noise {:.1} | Jitter {:.0} | Score {:.2}",
            m.scenario, m.cpu_mean, m.cpu_p95, m.cpu_max, m.gpu_mean, m.gpu_p95, m.gpu_max,
            m.gpu_power_mean_w, m.cpu_rpm_mean, m.gpu_rpm_mean, m.acoustic_index, m.rpm_jitter_per_s, m.score
        ));
        base_metrics.push(m);
    }

    // --- Pass B: 3-Thread Dynamic Thermal Scheduler ---
    logger.log("\n========== Pass B: Dynamic_3Thread_Scheduler (10 Scenarios, P01 -> P10) ==========");
    let scheduler =
        DynamicThermalScheduler::start(Arc::clone(&winio), Arc::clone(&atk), Arc::clone(&nvml));
    thread::sleep(Duration::from_millis(500));

    let mut dyn_metrics: Vec<ScenarioMetrics> = Vec::new();
    for &sc in &Scenario::SUITE10 {
        {
            let mut wg = winio.lock().unwrap();
            let ag = atk.lock().unwrap();
            let ng = nvml.lock().unwrap();
            cooldown_fast(&mut wg, &ag, &ng, &mut cpu_load, &mut logger);
        }

        let dur_s = sc.duration_secs();
        logger.log(&format!(
            "  >> [Dynamic] {} ({}, {}s)...",
            sc.name(),
            sc.label_zh(),
            dur_s
        ));

        scheduler.begin_scenario(sc.name());
        let workload = ActiveWorkload::start(sc);
        thread::sleep(Duration::from_secs(dur_s));
        workload.stop();
        scheduler.end_scenario();

        let all_rows = scheduler.snapshot_trace();
        let sc_rows: Vec<SampleRow> = all_rows
            .iter()
            .filter(|r| r.scenario == sc.name())
            .map(|r| SampleRow {
                elapsed_s: r.elapsed_s,
                scenario: r.scenario.clone(),
                cpu_temp: r.cpu_temp,
                gpu_temp: r.gpu_temp,
                cpu_rpm: r.cpu_rpm,
                gpu_rpm: r.gpu_rpm,
                cpu_pwm: r.cpu_pwm,
                gpu_pwm: r.gpu_pwm,
                cpu_load_pct: r.cpu_load_pct,
                gpu_power_w: r.gpu_power_w,
                cpu_eff_temp: r.cpu_t_fast,
                gpu_eff_temp: r.gpu_temp as f64,
            })
            .collect();

        let m = evaluate_scenario(sc.name(), &sc_rows);
        let mut node_counts: BTreeMap<String, usize> = BTreeMap::new();
        for r in all_rows.iter().filter(|r| r.scenario == sc.name()) {
            *node_counts.entry(r.active_node.clone()).or_insert(0) += 1;
        }
        let node_str = node_counts
            .iter()
            .map(|(k, v)| format!("{}({})", k, v))
            .collect::<Vec<_>>()
            .join(", ");

        logger.log(&format!(
            "     [Dyn  {}] CPU {:.1}/{:.1}/{}°C | GPU {:.1}/{:.1}/{}°C ({:.1}W) | RPM {:.0}/{:.0} | Noise {:.1} | Jitter {:.0} | Score {:.2} | Nodes: {}",
            m.scenario, m.cpu_mean, m.cpu_p95, m.cpu_max, m.gpu_mean, m.gpu_p95, m.gpu_max,
            m.gpu_power_mean_w, m.cpu_rpm_mean, m.gpu_rpm_mean, m.acoustic_index, m.rpm_jitter_per_s, m.score, node_str
        ));
        dyn_metrics.push(m);
    }

    let dyn_trace = scheduler.snapshot_trace();
    let transitions = scheduler.snapshot_transitions();
    scheduler.stop();
    winio.lock().unwrap().set_auto();

    // Save dynamic CSV
    let dyn_csv_path = out_dir.join("suite10_dynamic.csv");
    let mut dyn_csv = File::create(&dyn_csv_path).expect("create suite10_dynamic.csv");
    writeln!(
        dyn_csv,
        "elapsed_s,scenario,active_node,prev_node,blend_alpha,transition_count,cpu_temp,gpu_temp,cpu_rpm,gpu_rpm,cpu_pwm,gpu_pwm,cpu_load_pct,gpu_power_w,cpu_t_fast,cpu_t_slow,cpu_dt_per_s,cpu_burst_s,cpu_saturated,reason"
    )
    .unwrap();
    for r in &dyn_trace {
        let safe_reason = r.reason.replace(',', ";");
        let _ = writeln!(
            dyn_csv,
            "{:.2},{},{},{},{:.2},{},{},{},{},{},{},{},{:.1},{:.1},{:.2},{:.2},{:.2},{:.2},{},{}",
            r.elapsed_s, r.scenario, r.active_node, r.prev_node, r.blend_alpha, r.transition_count,
            r.cpu_temp, r.gpu_temp, r.cpu_rpm, r.gpu_rpm, r.cpu_pwm, r.gpu_pwm,
            r.cpu_load_pct, r.gpu_power_w, r.cpu_t_fast, r.cpu_t_slow, r.cpu_dt_per_s,
            r.cpu_burst_s, r.cpu_saturated, safe_reason
        );
    }
    let _ = dyn_csv.flush();

    // Compute equal-weight & priority-weighted totals
    let base_eq: f64 = base_metrics.iter().map(|m| m.score).sum();
    let dyn_eq: f64 = dyn_metrics.iter().map(|m| m.score).sum();
    let base_wt: f64 = Scenario::SUITE10
        .iter()
        .zip(base_metrics.iter())
        .map(|(sc, m)| sc.priority_weight() * m.score)
        .sum();
    let dyn_wt: f64 = Scenario::SUITE10
        .iter()
        .zip(dyn_metrics.iter())
        .map(|(sc, m)| sc.priority_weight() * m.score)
        .sum();

    let summary_json = serde_json::json!({
        "baseline_equal_score": base_eq,
        "dynamic_equal_score": dyn_eq,
        "baseline_weighted_score": base_wt,
        "dynamic_weighted_score": dyn_wt,
        "baseline_scenarios": base_metrics,
        "dynamic_scenarios": dyn_metrics,
        "transitions": transitions,
    });
    let _ = fs::write(
        out_dir.join("suite10_summary.json"),
        serde_json::to_string_pretty(&summary_json).unwrap_or_default(),
    );

    let report = render_suite10_report(
        &base_metrics,
        &dyn_metrics,
        base_eq,
        dyn_eq,
        base_wt,
        dyn_wt,
        &dyn_trace,
        &transitions,
    );
    let report_path = out_dir.join("suite10_report.md");
    let _ = fs::write(&report_path, report);
    logger.log(&format!(
        "\n=== Suite-10 Complete | Weighted: Base {:.2} -> Dyn {:.2} ({:+.1}%) | Equal: Base {:.2} -> Dyn {:.2} ({:+.1}%) ===",
        base_wt,
        dyn_wt,
        (dyn_wt - base_wt) / base_wt.max(1e-6) * 100.0,
        base_eq,
        dyn_eq,
        (dyn_eq - base_eq) / base_eq.max(1e-6) * 100.0,
    ));
    logger.log(&format!("Report saved to: {}", report_path.display()));
    logger.log("EC restored to Auto mode.");
}

#[allow(clippy::too_many_arguments)]
fn render_suite10_report(
    base: &[ScenarioMetrics],
    dynm: &[ScenarioMetrics],
    base_eq: f64,
    dyn_eq: f64,
    base_wt: f64,
    dyn_wt: f64,
    trace: &[DynamicSampleRow],
    transitions: &[TransitionEvent],
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# 10 种典型场景（按日常出现频率优先级）实机对比验证报告\n");

    let wt_imp = (dyn_wt - base_wt) / base_wt.max(1e-6) * 100.0;
    let eq_imp = (dyn_eq - base_eq) / base_eq.max(1e-6) * 100.0;
    let wins = base.iter().zip(dynm.iter()).filter(|(b, d)| d.score < b.score).count();

    let _ = writeln!(out, "## 1. 核心总结\n");
    let _ = writeln!(
        out,
        "- **频率加权综合损失分（贴近日常真实体验）**：静态基线 `{:.2}` → 动态调度器 **`{:.2}`** (**{:+.1}%**)",
        base_wt, dyn_wt, wt_imp
    );
    let _ = writeln!(
        out,
        "- **10 场景等权综合损失分**：静态基线 `{:.2}` → 动态调度器 **`{:.2}`** (**{:+.1}%**)",
        base_eq, dyn_eq, eq_imp
    );
    let _ = writeln!(
        out,
        "- **胜率**：动态调度器在 **{}/10** 个场景中优于静态联动基线\n",
        wins
    );

    let _ = writeln!(out, "## 2. 10 场景逐项对比（按频率优先级 P01 → P10）\n");
    let _ = writeln!(
        out,
        "| 优先级场景 | 权重 | 静态基线评分 | 动态调度评分 | 降幅 | 噪声对比 (Base→Dyn) | 抖动对比 (RPM/s) | CPU均值 (Base→Dyn) | GPU均值/功耗 |"
    );
    let _ = writeln!(
        out,
        "| :--- | ---: | ---: | ---: | ---: | :---: | :---: | :---: | :---: |"
    );
    for (i, sc) in Scenario::SUITE10.iter().enumerate() {
        let (Some(b), Some(d)) = (base.get(i), dynm.get(i)) else {
            continue;
        };
        let imp = (d.score - b.score) / b.score.max(1e-6) * 100.0;
        let _ = writeln!(
            out,
            "| {} ({}) | {:.2} | {:.2} | **{:.2}** | {:+.1}% | {:.1} → {:.1} | {:.0} → {:.0} | {:.1}°C → {:.1}°C | {:.1}°C ({:.0}W) |",
            sc.name(),
            sc.label_zh(),
            sc.priority_weight(),
            b.score,
            d.score,
            imp,
            b.acoustic_index,
            d.acoustic_index,
            b.rpm_jitter_per_s,
            d.rpm_jitter_per_s,
            b.cpu_mean,
            d.cpu_mean,
            d.gpu_mean,
            d.gpu_power_mean_w
        );
    }

    let _ = writeln!(out, "\n## 3. 动态调度器各场景工况节点驻留与热饱和分布\n");
    let _ = writeln!(out, "| 优先级场景 | CPU/GPU均值转速 (RPM) | 激活工况节点分布 | 热墙饱和占比 |");
    let _ = writeln!(out, "| :--- | :---: | :--- | ---: |");
    for (i, sc) in Scenario::SUITE10.iter().enumerate() {
        let Some(d) = dynm.get(i) else { continue };
        let rows: Vec<&DynamicSampleRow> = trace.iter().filter(|r| r.scenario == sc.name()).collect();
        let n = rows.len().max(1);
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        let mut sat = 0usize;
        for r in &rows {
            *counts.entry(r.active_node.as_str()).or_insert(0) += 1;
            if r.cpu_saturated {
                sat += 1;
            }
        }
        let dist = counts
            .iter()
            .map(|(k, v)| format!("`{}` {:.0}%", k, *v as f64 / n as f64 * 100.0))
            .collect::<Vec<_>>()
            .join(" / ");
        let _ = writeln!(
            out,
            "| {} | {:.0} / {:.0} | {} | {:.0}% |",
            sc.name(),
            d.cpu_rpm_mean,
            d.gpu_rpm_mean,
            dist,
            sat as f64 / n as f64 * 100.0
        );
    }

    let _ = writeln!(out, "\n## 4. 关键调度路径迁移记录（共 {} 次）\n", transitions.len());
    let _ = writeln!(out, "| 时刻 (s) | 场景 | 调度路径 | 触发原因 |");
    let _ = writeln!(out, "| ---: | :--- | :--- | :--- |");
    for tr in transitions.iter().take(45) {
        let _ = writeln!(
            out,
            "| {:.1} | {} | `{}` → `{}` | {} |",
            tr.elapsed_s, tr.scenario, tr.from, tr.to, tr.reason
        );
    }

    out
}

fn main() {
    let (mode, dll_path, out_dir, num_rounds) = parse_args();
    if mode == "dynamic" {
        run_dynamic_mode(&dll_path, &out_dir);
        return;
    }
    if mode == "suite10" {
        run_suite10_mode(&dll_path, &out_dir);
        return;
    }

    fs::create_dir_all(&out_dir).expect("create output dir");
    let mut logger = Logger::new(&out_dir.join("run.log"));

    logger.log("=== ASUS FX506HM Decoupled CPU/GPU Fan Curve Auto-Tuner Experiment ===");
    logger.log(&format!("DLL: {}", dll_path.display()));
    logger.log(&format!("OUT: {}", out_dir.display()));

    let mut winio = WinIo::open(&dll_path);
    let atk = AtkAcpi::open();
    let nvml = Nvml::open();
    let mut cpu_load = CpuLoad::new();
    let _ = cpu_load.sample();

    logger.log(&format!(
        "Hardware status: WinIO={}, NVML={}",
        winio.ready, nvml.ready
    ));
    if !winio.ready {
        logger.log("FATAL: WinIO is not ready! Must run as SYSTEM via PsExec64.exe -s.");
        std::process::exit(2);
    }

    let (ct, gt, cr, gr, _, gw) = sample_sensors(&winio, &atk, &nvml, &mut cpu_load);
    logger.log(&format!(
        "Initial sensors: CPU={}°C ({} RPM), GPU={}°C ({} RPM, {:.1}W)",
        ct, cr, gt, gr, gw
    ));

    let mut round_evals: Vec<RoundEvaluation> = Vec::new();
    let mut current_params = DualControllerParams::baseline_v021();
    let mut next_adjustments: Vec<String> = vec!["基线对照：当前 v0.2.1 默认联动均衡曲线".into()];

    for round in 0..num_rounds {
        logger.log(&format!(
            "\n========== Round {}/{}: {} ==========",
            round,
            num_rounds - 1,
            current_params.name
        ));

        let csv_path = out_dir.join(format!("round_{}_{}.csv", round, current_params.name));
        let mut csv = File::create(&csv_path).expect("create csv");
        writeln!(
            csv,
            "elapsed_s,scenario,cpu_temp,gpu_temp,cpu_rpm,gpu_rpm,cpu_pwm,gpu_pwm,cpu_load_pct,gpu_power_w,cpu_eff_temp,gpu_eff_temp"
        )
        .unwrap();

        let mut controller = DualFanController::new(current_params.clone());
        let mut scenario_metrics = Vec::new();
        let round_start = Instant::now();

        for &scenario in &Scenario::ALL {
            cooldown_normalize(&mut winio, &atk, &nvml, &mut cpu_load, &mut logger);
            controller.reset();

            let dur_s = scenario.duration_secs();
            logger.log(&format!("  >> Running {} ({}s)...", scenario.name(), dur_s));

            let workload = ActiveWorkload::start(scenario);
            let sc_start = Instant::now();
            let mut last_tick = Instant::now();
            let mut rows: Vec<SampleRow> = Vec::new();

            while sc_start.elapsed().as_secs_f64() < dur_s as f64 {
                let tick_start = Instant::now();
                let dt_s = last_tick.elapsed().as_secs_f64().clamp(0.1, 2.0);
                last_tick = tick_start;

                let (cpu_temp, gpu_temp, cpu_rpm, gpu_rpm, load, gpu_w) =
                    sample_sensors(&winio, &atk, &nvml, &mut cpu_load);

                let (mut cpu_pwm, mut gpu_pwm, cpu_eff, gpu_eff) =
                    controller.step(cpu_temp as f64, gpu_temp as f64, dt_s);

                if cpu_temp >= 98 || gpu_temp >= 92 {
                    cpu_pwm = 100;
                    gpu_pwm = 100;
                }
                winio.set_pwm(cpu_pwm, gpu_pwm);

                let row = SampleRow {
                    elapsed_s: round_start.elapsed().as_secs_f64(),
                    scenario: scenario.name().to_string(),
                    cpu_temp,
                    gpu_temp,
                    cpu_rpm,
                    gpu_rpm,
                    cpu_pwm,
                    gpu_pwm,
                    cpu_load_pct: load,
                    gpu_power_w: gpu_w,
                    cpu_eff_temp: cpu_eff,
                    gpu_eff_temp: gpu_eff,
                };
                let _ = writeln!(
                    csv,
                    "{:.2},{},{},{},{},{},{},{},{:.1},{:.1},{:.2},{:.2}",
                    row.elapsed_s,
                    row.scenario,
                    row.cpu_temp,
                    row.gpu_temp,
                    row.cpu_rpm,
                    row.gpu_rpm,
                    row.cpu_pwm,
                    row.gpu_pwm,
                    row.cpu_load_pct,
                    row.gpu_power_w,
                    row.cpu_eff_temp,
                    row.gpu_eff_temp
                );
                rows.push(row);

                let spent = tick_start.elapsed();
                if spent < Duration::from_millis(500) {
                    thread::sleep(Duration::from_millis(500) - spent);
                }
            }

            workload.stop();
            let _ = csv.flush();

            let m = evaluate_scenario(scenario.name(), &rows);
            logger.log(&format!(
                "     [{}] CPU {:.1}/{:.1}/{}°C (>=90:{:.0}%) | GPU {:.1}/{:.1}/{}°C ({:.1}W) | RPM {:.0}/{:.0} | Noise {:.1} | Jitter {:.0} | Score {:.2}",
                m.scenario,
                m.cpu_mean,
                m.cpu_p95,
                m.cpu_max,
                m.cpu_throttle_pct,
                m.gpu_mean,
                m.gpu_p95,
                m.gpu_max,
                m.gpu_power_mean_w,
                m.cpu_rpm_mean,
                m.gpu_rpm_mean,
                m.acoustic_index,
                m.rpm_jitter_per_s,
                m.score
            ));
            scenario_metrics.push(m);
        }

        let total_score: f64 = scenario_metrics.iter().map(|s| s.score).sum();
        logger.log(&format!(
            "=== Round {} Complete | Total Score: {:.2} ===",
            round, total_score
        ));

        let eval = RoundEvaluation {
            round,
            name: current_params.name.clone(),
            params: current_params.clone(),
            scenarios: scenario_metrics,
            total_score,
            adjustments: next_adjustments.clone(),
        };
        round_evals.push(eval);

        if let Ok(json) = serde_json::to_string_pretty(&round_evals) {
            let _ = fs::write(out_dir.join("summary.json"), json);
        }
        let report = render_markdown_report(&round_evals);
        let _ = fs::write(out_dir.join("report.md"), report);

        if round + 1 < num_rounds {
            if round == 0 {
                current_params = DualControllerParams::decoupled_initial();
                next_adjustments = vec![
                    "启用 CPU/GPU 独立解耦温控曲线".into(),
                    "引入双时间常数非对称滤波 (burst_hold_s=1.8s) 抑制短时 PL2 突刺锯齿".into(),
                    "引入正向 dT/dt 温升前馈 (lead_kd=0.55) 与共享热管跨通道协同 (cross_c2g=0.55)".into(),
                ];
            } else {
                let prev = round_evals.last().unwrap();
                let best = round_evals
                    .iter()
                    .filter(|r| !r.params.linked_baseline)
                    .min_by(|a, b| a.total_score.total_cmp(&b.total_score))
                    .unwrap_or(prev);
                let (next_p, notes) = propose_next_params(round + 1, prev, best);
                current_params = next_p;
                next_adjustments = notes;
            }
        }
    }

    winio.set_auto();
    logger.log("\nAll rounds complete! EC restored to Auto mode.");
    logger.log(&format!("Report saved to: {}", out_dir.join("report.md").display()));
}
