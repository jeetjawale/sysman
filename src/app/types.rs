use crate::collectors::{self, ProcessRow};
use crate::config::Config;
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::Receiver;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Overview,
    Cpu,
    Memory,
    Processes,
    Containers,
    Network,
    Disk,
    Gpu,
    Services,
    Logs,
    Hardware,
    Help,
}

#[derive(Default)]
pub struct HistoryStore {
    pub cpu_total: VecDeque<u64>,
    pub cpu_temp: VecDeque<u64>,
    pub memory_used: VecDeque<u64>,
    pub swap_used: VecDeque<u64>,
    pub network_rx: VecDeque<u64>,
    pub network_tx: VecDeque<u64>,
    pub per_core: Vec<VecDeque<u64>>,
    pub network_chart_rx: Vec<(f64, f64)>,
    pub network_chart_tx: Vec<(f64, f64)>,
    pub process_cpu: HashMap<String, VecDeque<u64>>,
    pub gpu_util: VecDeque<u64>,
    pub gpu_vram: VecDeque<u64>,
    pub gpu_temp: VecDeque<u64>,
    pub gpu_power: VecDeque<u64>,
    pub gpu_fan: VecDeque<u64>,
}

#[derive(Clone)]
pub struct NetworkInterfaceView {
    pub name: String,
    pub addresses: String,
    pub state: String,
    pub mac: String,
    pub mtu: String,
    pub rx_rate: u64,
    pub tx_rate: u64,
    pub total_rx: u64,
    pub total_tx: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProcessViewMode {
    Flat,
    Tree,
    User,
    Service,
    Container,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LogLevelFilter {
    All,
    Error,
    Warn,
    Info,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LogSourceFilter {
    All,
    Journal,
    Syslog,
    Dmesg,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConnectionStateFilter {
    All,
    Established,
    Listen,
    Closing,
    Suspicious,
}

#[derive(Clone, Copy)]
pub struct ProcessViewRow<'a> {
    pub process: &'a ProcessRow,
    pub depth: usize,
}

#[derive(Clone)]
pub struct MemoryLeakSuspect {
    pub pid: String,
    pub name: String,
    pub current_memory: u64,
    pub growth_rate: u64,
    pub streak: u8,
}

pub enum DiskScanEvent {
    Progress(String),
    Complete {
        mount: String,
        dir_rows: Vec<(String, u64)>,
        large_rows: Vec<(String, u64)>,
    },
    Failed(String),
}

#[derive(Clone)]
pub struct SettingsState {
    pub working_config: Config,
    pub selected_index: usize,
}

pub struct UiState {
    pub active_tab: Tab,
    pub process_scroll: usize,
    pub container_scroll: usize,
    pub network_scroll: usize,
    pub connection_scroll: usize,
    pub disk_scroll: usize,
    pub service_scroll: usize,
    pub logs_scroll: usize,
    pub process_sort: crate::cli::ProcessSort,
    pub process_view: ProcessViewMode,
    pub process_tree_depth: usize,
    pub process_filter: String,
    pub logs_query: String,
    pub logs_since_value: String,
    pub logs_level_filter: LogLevelFilter,
    pub logs_source_filter: LogSourceFilter,
    pub logs_autoscroll: bool,
    pub connection_state_filter: ConnectionStateFilter,
    pub service_state_filter: crate::cli::ServiceState,
    pub theme: crate::theme::Theme,
    pub is_loading: bool,
    pub container_view_logs: bool,
    pub animation_frame: u32,
    pub tab_transition: Option<(Tab, u32)>,
    pub anim_manager: crate::animation::AnimationManager,
    pub process_chart_labels: Vec<String>,
    pub disk_chart_labels: Vec<String>,
    pub dir_scan_rows: Vec<(String, u64)>,
    pub dir_scan_target: Option<String>,
    pub dir_scan_depth: usize,
    pub large_file_rows: Vec<(String, u64)>,
    pub interfaces: Vec<NetworkInterfaceView>,
    pub error_spike: Option<String>,
    pub error_count_history: VecDeque<u32>,
    pub logs_journal: Vec<String>,
    pub logs_syslog: Vec<String>,
    pub logs_dmesg: Vec<String>,
    pub process_open_files: Result<Vec<String>, String>,
    pub process_open_ports: Vec<String>,
    pub process_detail_error: Option<String>,
    pub process_cmdline: Option<String>,
    pub process_environ: Vec<String>,
    pub process_maps: Vec<String>,
    pub network_tool_output: Vec<String>,
    pub container_logs: Vec<String>,
    pub container_logs_error: Option<String>,
    #[cfg(feature = "debug-ui")]
    pub debug_hud: DebugHudState,
}

#[cfg(feature = "debug-ui")]
pub struct DebugHudState {
    pub show: bool,
    pub draw_count: u64,
    pub last_draw_ms: f64,
    pub last_collect_ms: f64,
}

pub struct SelectionState {
    pub selected_pids: std::collections::HashSet<String>,
    pub selected_services: std::collections::HashSet<String>,
    pub container_logs_id: Option<String>,
    pub pending_g: bool,
}

pub struct OverlayState {
    pub settings_open: bool,
    pub settings_state: Option<SettingsState>,
    pub renice_input: bool,
    pub renice_value: String,
    pub pin_input: bool,
    pub pin_core_value: String,
    pub filter_input: bool,
    pub network_tool_input: bool,
    pub network_tool_value: String,
    pub logs_regex_input: bool,
    pub logs_since_input: bool,
    pub confirmation: Option<ConfirmationDialog>,
}

#[derive(Clone)]
#[allow(dead_code)]
pub enum ConfirmationAction {
    KillProcess {
        pids: Vec<String>,
        name: String,
        force: bool,
    },
    KillConnection {
        local: String,
        remote: String,
    },
    StopService {
        services: Vec<String>,
        name: String,
    },
}

#[derive(Clone)]
pub struct ConfirmationDialog {
    pub message: String,
    pub action: ConfirmationAction,
}

pub struct BackgroundJobs {
    pub disk_scan_receiver: Option<Receiver<DiskScanEvent>>,
    pub disk_scan_in_progress: bool,
    pub disk_scan_progress: Option<String>,
    pub disk_scan_started_at: Option<std::time::Instant>,
    pub network_tool_receiver: Option<Receiver<Vec<String>>>,
    pub network_tool_loading: bool,
}

pub(crate) const HISTORY_CAPACITY: usize = 60;

// -- Helpers -----------------------------------------------------------

pub(crate) fn push_history_value(history: &mut VecDeque<u64>, value: u64) {
    if history.len() >= HISTORY_CAPACITY {
        history.pop_front();
    }
    history.push_back(value);
}

pub(crate) fn average_gpu_metric(
    devices: &[collectors::host::GpuRuntimeDevice],
    metric: impl Fn(&collectors::host::GpuRuntimeDevice) -> Option<f64>,
) -> Option<f64> {
    let mut total = 0.0;
    let mut count = 0usize;
    for device in devices {
        if let Some(value) = metric(device) {
            total += value;
            count += 1;
        }
    }
    (count > 0).then_some(total / count as f64)
}

pub(crate) fn logs_matches_level(line: &str, level: LogLevelFilter) -> bool {
    let lower = line.to_ascii_lowercase();
    let is_error = lower.contains("error")
        || lower.contains(" err ")
        || lower.contains("failed")
        || lower.contains("panic")
        || lower.contains("fatal")
        || lower.contains("crit");
    let is_warn = lower.contains("warn");
    let is_info = lower.contains("info");

    match level {
        LogLevelFilter::All => true,
        LogLevelFilter::Error => is_error,
        LogLevelFilter::Warn => is_warn,
        LogLevelFilter::Info => is_info,
    }
}

pub(crate) fn is_error_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("error")
        || lower.contains(" err ")
        || lower.contains("failed")
        || lower.contains("panic")
        || lower.contains("fatal")
        || lower.contains("crit")
}
