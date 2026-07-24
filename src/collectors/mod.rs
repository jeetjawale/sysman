pub mod containers;
pub mod gpu;
pub mod host;
pub mod logs;
pub mod netstat;
pub mod plugin;
pub mod procs;
pub mod provider;
pub mod scheduler;
pub mod security;
pub mod storage;
pub mod systemd;
pub mod thermal;
pub mod users;

// Re-export core types
pub use host::{CpuRuntimeInfo, GpuRuntimeInfo, HardwareInfo, MemoryRuntimeInfo};
pub use netstat::{ConnectionRow, ProcessNetRow};
pub use plugin::{
    Collector, CollectorError, CollectorMeta, CollectorOutput, DiagnosticInfo, RefreshStrategy,
    interpret_error,
};
pub use procs::ProcessRow;
pub use provider::{CommandProvider, RealProvider};
pub use scheduler::Scheduler;
pub use storage::{DiskIoCounters, DiskIoRow, DiskRow, SmartHealthRow};
pub use systemd::{ServiceFailureDetails, ServiceRow, ServiceStateCounts, ServiceSummary};

use crate::cli::{ProcessSort, ServiceState};
use anyhow::Result;
use std::collections::HashMap;
use sysinfo::{ProcessesToUpdate, System};

#[derive(Debug, Clone, Copy, Default)]
pub struct CollectionFilter {
    pub medium_lane: bool,
    pub slow_lane: bool,
    pub active_tab: crate::app::Tab,
}

/// Complete system snapshot for TUI display.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub host: String,
    pub os: String,
    pub kernel: String,
    pub uptime: u64,
    pub cpu_usage: f32,
    pub cpu_cores: usize,
    pub used_memory: u64,
    pub total_memory: u64,
    pub available_memory: u64,
    pub cached_memory: u64,
    pub used_swap: u64,
    pub total_swap: u64,
    pub process_count: usize,
    pub load_average: String,
    pub cpu_per_core: Vec<f32>,
    pub cpu_runtime: CpuRuntimeInfo,
    pub gpu_runtime: GpuRuntimeInfo,
    pub memory_runtime: MemoryRuntimeInfo,
    pub hardware: HardwareInfo,
    pub disks: Vec<DiskRow>,
    pub processes: Vec<ProcessRow>,
    pub connections: Vec<ConnectionRow>,
    pub network_process_rows: Vec<ProcessNetRow>,
    pub disk_io_rows: Vec<DiskIoRow>,
    pub smart_health_rows: Vec<SmartHealthRow>,
    pub services: Vec<ServiceRow>,
    pub service_summary: Option<ServiceSummary>,
    pub service_state_counts: Option<ServiceStateCounts>,
    pub containers: Vec<containers::ContainerRow>,
    pub log_stats: LogStats,
    pub logs_journal: Vec<String>,
    pub logs_syslog: Vec<String>,
    pub logs_dmesg: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogStats {
    #[allow(dead_code)]
    pub error_count: usize,
    #[allow(dead_code)]
    pub warning_count: usize,
    pub spike_detected: bool,
    #[allow(dead_code)]
    pub recent_errors: Vec<String>,
    pub explanation: Option<String>,
}

/// Collect a full system snapshot for display.
#[allow(clippy::too_many_arguments)]
pub async fn collect_snapshot(
    sys: &mut System,
    provider: &dyn CommandProvider,
    _service_state: ServiceState,
    process_limit: usize,
    filter: CollectionFilter,
    previous: Option<&Snapshot>,
    process_cache: &mut procs::ProcessCache,
    network_process_counters: &mut HashMap<u32, (u64, u64)>,
    disk_io_counters: &mut DiskIoCounters,
    elapsed: f64,
) -> Result<Snapshot> {
    sys.refresh_all();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    sys.refresh_cpu_usage();

    let should_collect_disks = filter.slow_lane
        || filter.active_tab == crate::app::Tab::Disk
        || filter.active_tab == crate::app::Tab::Overview;
    let mut disks = if should_collect_disks {
        storage::collect_disks(provider).await
    } else {
        previous.map(|p| p.disks.clone()).unwrap_or_default()
    };
    disks.sort_by(|a, b| b.usage.total_cmp(&a.usage));

    let (disk_io_rows, new_disk_io_counters) =
        storage::collect_disk_io_rates(disk_io_counters, elapsed);
    *disk_io_counters = new_disk_io_counters;

    let smart_health_rows = if filter.slow_lane || filter.active_tab == crate::app::Tab::Disk {
        storage::collect_smart_health(provider, 8).await
    } else {
        previous
            .map(|p| p.smart_health_rows.clone())
            .unwrap_or_default()
    };

    let processes = procs::collect_processes(sys, process_limit, ProcessSort::Cpu, process_cache);

    let connections = if filter.active_tab == crate::app::Tab::Network {
        netstat::collect_connections(provider, 200).await
    } else {
        previous.map(|p| p.connections.clone()).unwrap_or_default()
    };

    let (network_process_rows, new_net_counters) = if filter.active_tab == crate::app::Tab::Network
    {
        netstat::collect_process_bandwidth(provider, network_process_counters, elapsed, 12).await
    } else {
        (
            previous
                .map(|p| p.network_process_rows.clone())
                .unwrap_or_default(),
            network_process_counters.clone(),
        )
    };
    *network_process_counters = new_net_counters;

    let services = previous.map(|p| p.services.clone()).unwrap_or_default();
    let service_summary = if cfg!(target_os = "linux") {
        previous.and_then(|p| p.service_summary)
    } else {
        None
    };
    let service_state_counts = if cfg!(target_os = "linux") {
        previous.and_then(|p| p.service_state_counts)
    } else {
        None
    };

    let should_collect_hardware =
        filter.slow_lane || filter.active_tab == crate::app::Tab::Hardware;
    let hardware = if should_collect_hardware {
        host::collect_hardware_info(provider).await
    } else {
        previous.map(|p| p.hardware.clone()).unwrap_or_default()
    };

    let should_collect_gpu = filter.medium_lane || filter.active_tab == crate::app::Tab::Gpu;
    let gpu_runtime = if should_collect_gpu {
        host::collect_gpu_runtime_info(provider).await
    } else {
        previous.map(|p| p.gpu_runtime.clone()).unwrap_or_default()
    };

    let containers = previous.map(|p| p.containers.clone()).unwrap_or_default();

    let log_stats = previous.map(|p| p.log_stats.clone()).unwrap_or_default();
    let logs_journal = previous.map(|p| p.logs_journal.clone()).unwrap_or_default();
    let logs_syslog = previous.map(|p| p.logs_syslog.clone()).unwrap_or_default();
    let logs_dmesg = previous.map(|p| p.logs_dmesg.clone()).unwrap_or_default();

    let load = System::load_average();

    Ok(Snapshot {
        host: host::host_name(),
        os: host::os_label(),
        kernel: System::kernel_version().unwrap_or_else(|| "unknown".into()),
        uptime: System::uptime(),
        cpu_usage: sys.global_cpu_usage(),
        cpu_cores: sys.cpus().len(),
        used_memory: sys.used_memory(),
        total_memory: sys.total_memory(),
        available_memory: sys.available_memory(),
        cached_memory: host::linux_cached_memory().unwrap_or(0),
        used_swap: sys.used_swap(),
        total_swap: sys.total_swap(),
        process_count: sys.processes().len(),
        load_average: format!("{:.2} / {:.2} / {:.2}", load.one, load.five, load.fifteen),
        cpu_per_core: sys.cpus().iter().map(|cpu| cpu.cpu_usage()).collect(),
        cpu_runtime: host::collect_cpu_runtime_info(),
        gpu_runtime,
        memory_runtime: host::collect_memory_runtime_info(),
        hardware,
        disks,
        processes,
        connections,
        network_process_rows,
        disk_io_rows,
        smart_health_rows,
        services,
        service_summary,
        service_state_counts,
        containers,
        log_stats,
        logs_journal,
        logs_syslog,
        logs_dmesg,
    })
}

pub struct CoreCollector {
    sys: tokio::sync::RwLock<System>,
    process_cache: tokio::sync::RwLock<procs::ProcessCache>,
    network_process_counters: tokio::sync::RwLock<HashMap<u32, (u64, u64)>>,
    disk_io_counters: tokio::sync::RwLock<DiskIoCounters>,
    last_collection: tokio::sync::RwLock<std::time::Instant>,
}

impl CoreCollector {
    pub fn new() -> Self {
        Self {
            sys: tokio::sync::RwLock::new(System::new_all()),
            process_cache: tokio::sync::RwLock::new(procs::ProcessCache::new()),
            network_process_counters: tokio::sync::RwLock::new(HashMap::new()),
            disk_io_counters: tokio::sync::RwLock::new(DiskIoCounters::default()),
            last_collection: tokio::sync::RwLock::new(std::time::Instant::now()),
        }
    }
}

impl Default for CoreCollector {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait]
impl Collector for CoreCollector {
    fn metadata(&self) -> CollectorMeta {
        CollectorMeta {
            id: "core",
            name: "Core Metrics",
            strategy: RefreshStrategy::Fixed(std::time::Duration::from_secs(1)),
            priority: 1,
        }
    }

    async fn collect(
        &self,
        provider: &dyn CommandProvider,
        previous: Option<&Snapshot>,
    ) -> Result<CollectorOutput, CollectorError> {
        let elapsed = {
            let mut last = self.last_collection.write().await;
            let now = std::time::Instant::now();
            let e = now.duration_since(*last).as_secs_f64().max(0.1);
            *last = now;
            e
        };

        let mut sys = self.sys.write().await;
        let mut process_cache = self.process_cache.write().await;
        let mut net_counters = self.network_process_counters.write().await;
        let mut disk_counters = self.disk_io_counters.write().await;

        let filter = CollectionFilter {
            medium_lane: true, // Core metrics are collected every tick
            slow_lane: true,
            active_tab: crate::app::Tab::Overview, // Default to Overview for background collection
        };

        let snapshot = collect_snapshot(
            &mut sys,
            provider,
            ServiceState::All,
            200,
            filter,
            previous,
            &mut process_cache,
            &mut net_counters,
            &mut disk_counters,
            elapsed,
        )
        .await
        .map_err(|e| CollectorError::CollectionFailed(e.to_string()))?;

        Ok(CollectorOutput {
            collector_id: "core",
            payload: Some(Box::new(snapshot)),
            error: None,
        })
    }

    fn is_visible(&self, _active_tab: &str) -> bool {
        // Core collector is always "visible" because it gathers essential background data
        true
    }
}

// ---------------------------------------------------------------------------
// Shared utilities
// ---------------------------------------------------------------------------

/// Format byte count as human-readable string (e.g. "1.5 GB").
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Format seconds as "Xd Yh Zm" duration string.
pub fn format_duration(seconds: u64) -> String {
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3_600;
    let minutes = (seconds % 3_600) / 60;
    if days > 0 {
        format!("{days}d {hours}h {minutes}m")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else if minutes > 0 {
        format!("{minutes}m")
    } else {
        format!("{seconds}s")
    }
}

/// Compute usage percentage safely (handles zero total).
pub fn percentage(used: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        used as f64 * 100.0 / total as f64
    }
}

/// Truncate string with "…" suffix if too long.
pub fn truncate(value: &str, max_len: usize) -> String {
    let count = value.chars().count();
    if count <= max_len {
        return value.to_string();
    }
    if max_len <= 1 {
        return "…".to_string();
    }
    let truncated: String = value.chars().take(max_len - 1).collect();
    format!("{truncated}…")
}

pub trait RwLockExt<T> {
    fn read_recovered(&self) -> std::sync::RwLockReadGuard<'_, T>;
    fn write_recovered(&self) -> std::sync::RwLockWriteGuard<'_, T>;
}

impl<T> RwLockExt<T> for std::sync::RwLock<T> {
    fn read_recovered(&self) -> std::sync::RwLockReadGuard<'_, T> {
        self.read().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn write_recovered(&self) -> std::sync::RwLockWriteGuard<'_, T> {
        self.write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_in_human_units() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1024), "1.0 KB");
        assert_eq!(format_bytes(1024 * 1024), "1.0 MB");
    }

    #[test]
    fn formats_duration() {
        assert_eq!(format_duration(59), "59s");
        assert_eq!(format_duration(60), "1m");
        assert_eq!(format_duration(3_661), "1h 1m");
        assert_eq!(format_duration(90_061), "1d 1h 1m");
    }

    #[test]
    fn computes_percentages_safely() {
        assert_eq!(percentage(10, 0), 0.0);
        assert_eq!(percentage(50, 200), 25.0);
    }

    #[test]
    fn truncates_long_values() {
        assert_eq!(truncate("short", 10), "short");
        assert_eq!(truncate("abcdefghijkl", 6), "abcde…");
    }

    #[tokio::test]
    async fn test_core_collector_compilation_and_metadata() {
        let collector = CoreCollector::new();
        let meta = collector.metadata();
        assert_eq!(meta.id, "core");
        assert_eq!(meta.priority, 1);
        assert!(collector.is_visible("Overview"));
        assert!(collector.is_visible("Any Tab"));
    }

    #[tokio::test]
    async fn test_core_collector_collect_cycle() {
        use crate::collectors::provider::{CommandOutput, MockBehavior, MockProvider};
        use std::collections::HashMap;

        let mut responses = HashMap::new();
        // Mock hostname
        responses.insert(
            "hostname".to_string(),
            MockBehavior::Success(CommandOutput {
                stdout: "test-host\n".into(),
                stderr: String::new(),
                success: true,
            }),
        );
        // Mock netstat output (ss -tunapH)
        responses.insert(
            "ss -tunapH".to_string(),
            MockBehavior::Success(CommandOutput {
                stdout: "tcp ESTAB 0 0 127.0.0.1:8080 127.0.0.1:12345 users:((\"test-proc\",pid=1234,fd=5))\n"
                    .into(),
                stderr: String::new(),
                success: true,
            }),
        );
        // Mock disk info
        responses.insert(
            "df -PT".to_string(),
            MockBehavior::Success(CommandOutput {
                stdout: "Filesystem Type Size Used Avail Use% Mounted on\n/dev/sda1 ext4 100G 50G 50G 50% /\n"
                    .into(),
                stderr: String::new(),
                success: true,
            }),
        );

        let provider = MockProvider { responses };
        let mut sys = System::new_all();
        let mut cache = procs::ProcessCache::new();
        let mut net_counters = HashMap::new();
        let mut disk_counters = DiskIoCounters::default();
        let filter = CollectionFilter {
            medium_lane: true,
            slow_lane: true,
            active_tab: crate::app::Tab::Network, // Key: Enable network collection
        };

        let snapshot = collect_snapshot(
            &mut sys,
            &provider,
            ServiceState::All,
            200,
            filter,
            None,
            &mut cache,
            &mut net_counters,
            &mut disk_counters,
            1.0,
        )
        .await
        .expect("Snapshot collection failed");

        // Verify async fields
        assert!(!snapshot.connections.is_empty());
        assert_eq!(snapshot.connections[0].process_name, "test-proc");
        assert_eq!(snapshot.connections[0].pid, Some(1234));
        // Verify disk info (at least one disk present)
        assert!(!snapshot.disks.is_empty());
    }

    #[test]
    fn test_rwlock_poison_recovery() {
        use std::sync::Arc;
        use std::sync::RwLock;
        use std::thread;

        let lock = Arc::new(RwLock::new(42));
        let lock_clone = Arc::clone(&lock);

        let handle = thread::spawn(move || {
            let _guard = lock_clone.write().unwrap();
            panic!("Poisoning the lock intentionally!");
        });

        // The thread must panic
        assert!(handle.join().is_err());

        // Verify that the standard read/write panics
        assert!(lock.read().is_err());
        assert!(lock.write().is_err());

        // Verify that read_recovered() successfully recovers the poisoned lock
        {
            let read_guard = lock.read_recovered();
            assert_eq!(*read_guard, 42);
        }

        // Verify that write_recovered() successfully recovers and allows mutating
        {
            let mut write_guard = lock.write_recovered();
            assert_eq!(*write_guard, 42);
            *write_guard = 100;
        }

        // Verify the mutated value can be read after recovery
        {
            let read_guard = lock.read_recovered();
            assert_eq!(*read_guard, 100);
        }
    }
}
