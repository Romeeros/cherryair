use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicU8, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, MINIMUM_CPU_UPDATE_INTERVAL};
use tauri::{Emitter, State, WebviewWindow};

const HISTORY_LENGTH: usize = 60;
const INTERVAL: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
#[repr(u8)]
pub enum ReportLevel {
    Silent,
    Summary,
    Detailed,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Sample {
    timestamp: u64,
    cpu: f32,
    ram: f64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProcessUsage {
    pid: u32,
    name: String,
    cpu: f32,
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    cpu: Option<f32>,
    ram_used: u64,
    ram_total: u64,
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    #[serde(flatten)]
    summary: Summary,
    history: VecDeque<Sample>,
    processes: Vec<ProcessUsage>,
    processes_ready: bool,
}

pub struct Monitor {
    metrics: Arc<Mutex<Metrics>>,
    report_level: Arc<AtomicU8>,
    shutdown: Mutex<Option<(mpsc::Sender<()>, thread::JoinHandle<()>)>>,
}

impl Monitor {
    pub fn start(window: WebviewWindow) -> std::io::Result<Self> {
        let metrics = Arc::new(Mutex::new(Metrics::default()));
        let report_level = Arc::new(AtomicU8::new(ReportLevel::Silent as u8));
        let (sender, receiver) = mpsc::channel();
        let worker = {
            let metrics = metrics.clone();
            let report_level = report_level.clone();
            thread::Builder::new()
                .name("cherryair-metrics".into())
                .spawn(move || {
                    let mut system = System::new();
                    let mut snapshot = Metrics::default();
                    let mut last_cpu = None;
                    let mut last_processes = None;
                    let mut process_system = None;

                    loop {
                        let started = Instant::now();
                        system.refresh_memory();
                        snapshot.summary.ram_used = system.used_memory();
                        snapshot.summary.ram_total = system.total_memory();

                        system.refresh_cpu_usage();
                        if last_cpu.is_some_and(|previous| {
                            started.duration_since(previous) >= MINIMUM_CPU_UPDATE_INTERVAL
                        }) {
                            let cpu = system.global_cpu_usage().clamp(0., 100.);
                            let ram = snapshot.summary.ram_used as f64
                                / snapshot.summary.ram_total.max(1) as f64
                                * 100.;
                            snapshot.summary.cpu = Some(cpu);
                            snapshot.history.push_back(Sample {
                                timestamp: SystemTime::now()
                                    .duration_since(UNIX_EPOCH)
                                    .unwrap_or_default()
                                    .as_millis() as u64,
                                cpu,
                                ram,
                            });
                            if snapshot.history.len() > HISTORY_LENGTH {
                                snapshot.history.pop_front();
                            }
                        }
                        last_cpu = Some(started);

                        let level = report_level.load(Ordering::Relaxed);
                        snapshot.processes.clear();
                        snapshot.processes_ready = false;
                        if level == ReportLevel::Detailed as u8 {
                            let process_system = process_system.get_or_insert_with(System::new);
                            process_system.refresh_processes_specifics(
                                ProcessesToUpdate::All,
                                true,
                                ProcessRefreshKind::nothing().with_cpu(),
                            );
                            if last_processes.is_some_and(|previous| {
                                started.duration_since(previous) >= MINIMUM_CPU_UPDATE_INTERVAL
                            }) {
                                let cores = system.cpus().len().max(1) as f32;
                                let mut candidates: Vec<_> = process_system
                                    .processes()
                                    .iter()
                                    .filter(|(pid, process)| {
                                        pid.as_u32() != 0 && !process.name().is_empty()
                                    })
                                    .map(|(pid, process)| {
                                        (
                                            pid.as_u32(),
                                            process,
                                            (process.cpu_usage() / cores).clamp(0., 100.),
                                        )
                                    })
                                    .collect();
                                candidates.sort_unstable_by(
                                    |(left_pid, _, left_cpu), (right_pid, _, right_cpu)| {
                                        right_cpu.total_cmp(left_cpu).then(left_pid.cmp(right_pid))
                                    },
                                );
                                snapshot
                                    .processes
                                    .extend(candidates.into_iter().take(3).map(
                                        |(pid, process, cpu)| ProcessUsage {
                                            pid,
                                            name: process.name().to_string_lossy().into_owned(),
                                            cpu,
                                        },
                                    ));
                                snapshot.processes_ready = true;
                            }
                            last_processes = Some(started);
                        } else {
                            last_processes = None;
                            process_system = None;
                        }

                        if let Ok(mut current) = metrics.lock() {
                            *current = snapshot.clone();
                        }
                        if level == ReportLevel::Detailed as u8 {
                            let _ = window.emit_to("main", "performance-sample", &snapshot);
                        } else if level == ReportLevel::Summary as u8 {
                            let _ =
                                window.emit_to("main", "performance-summary", &snapshot.summary);
                        }
                        if !matches!(
                            receiver.recv_timeout(INTERVAL.saturating_sub(started.elapsed())),
                            Err(mpsc::RecvTimeoutError::Timeout)
                        ) {
                            break;
                        }
                    }
                })?
        };
        Ok(Self {
            metrics,
            report_level,
            shutdown: Mutex::new(Some((sender, worker))),
        })
    }

    pub fn report(&self, level: ReportLevel) {
        self.report_level.store(level as u8, Ordering::Relaxed);
    }

    pub fn stop(&self) {
        if let Some((sender, worker)) = self
            .shutdown
            .lock()
            .ok()
            .and_then(|mut shutdown| shutdown.take())
        {
            let _ = sender.send(());
            let _ = worker.join();
        }
    }
}

#[tauri::command]
pub fn read_metrics(state: State<'_, Monitor>) -> Result<Metrics, String> {
    state
        .metrics
        .lock()
        .map(|snapshot| snapshot.clone())
        .map_err(|_| "Metrik tidak tersedia.".into())
}

#[tauri::command]
pub fn watch_metrics(state: State<'_, Monitor>, level: ReportLevel) {
    state.report(level);
}
