use super::CommandProvider;
use std::fs;
use std::path::Path;
use sysinfo::System;

// Re-export GPU types and collectors so that external modules don't break
#[allow(unused_imports)]
pub use super::gpu::GpuProcessRow;
pub use super::gpu::{GpuRuntimeDevice, GpuRuntimeInfo, collect_gpu_runtime_info};

use super::security::{collect_failed_logins, collect_firewall_status, collect_security_modules};
use super::thermal::{collect_battery_info, collect_temperatures};
use super::users::{collect_logged_in_users, collect_login_history, collect_ssh_sessions};

#[derive(Debug, Clone, Default)]
pub struct CpuRuntimeInfo {
    pub current_freq_mhz: Option<u64>,
    pub governor: Option<String>,
    pub context_switches: Option<u64>,
    pub throttle_count: Option<u64>,
    pub temperature_c: Option<f64>,
}

#[derive(Debug, Clone, Default)]
pub struct MemoryPressureInfo {
    pub some_avg10: f64,
    pub some_avg60: f64,
    pub full_avg10: f64,
    pub full_avg60: f64,
}

#[derive(Debug, Clone, Default)]
pub struct MemoryPageFaultInfo {
    pub minor: u64,
    pub major: u64,
}

#[derive(Debug, Clone, Default)]
pub struct MemoryRuntimeInfo {
    pub pressure: Option<MemoryPressureInfo>,
    pub page_faults: Option<MemoryPageFaultInfo>,
}

#[derive(Debug, Clone, Default)]
pub struct HardwareInfo {
    pub cpu_model: String,
    pub cpu_arch: String,
    pub cpu_cache: String,
    pub temperatures: Vec<String>,
    pub gpu_info: Vec<String>,
    pub battery_info: Vec<String>,
    pub login_users: Vec<String>,
    pub login_history: Vec<String>,
    pub ssh_sessions: Vec<String>,
    pub failed_logins: Vec<String>,
    pub firewall_status: Vec<String>,
    pub security_modules: Vec<String>,
}

/// System hostname.
pub fn host_name() -> String {
    System::host_name().unwrap_or_else(|| "unknown".into())
}

/// "Linux 6.x" style OS label.
pub fn os_label() -> String {
    let name = System::name().unwrap_or_else(|| "unknown".into());
    let version = System::os_version().unwrap_or_else(|| "unknown".into());
    format!("{name} {version}")
}

/// Parse PRETTY_NAME from /etc/os-release.
pub fn linux_distribution() -> Option<String> {
    let content = fs::read_to_string("/etc/os-release").ok()?;
    let pretty_name = content.lines().find_map(|line| {
        line.strip_prefix("PRETTY_NAME=")
            .map(|value| value.trim_matches('"').to_string())
    })?;
    Some(pretty_name)
}

/// Parse "Cached:" from /proc/meminfo (bytes).
pub fn linux_cached_memory() -> Option<u64> {
    let content = fs::read_to_string("/proc/meminfo").ok()?;
    content.lines().find_map(|line| {
        let value = line.strip_prefix("Cached:")?;
        let kb = value.split_whitespace().next()?.parse::<u64>().ok()?;
        Some(kb * 1024)
    })
}

pub async fn collect_hardware_info(provider: &dyn CommandProvider) -> HardwareInfo {
    HardwareInfo {
        cpu_model: cpu_model().unwrap_or_else(|| "unknown".into()),
        cpu_arch: std::env::consts::ARCH.into(),
        cpu_cache: cpu_cache().unwrap_or_else(|| "unknown".into()),
        temperatures: collect_temperatures(provider).await,
        gpu_info: super::gpu::collect_gpu_info(provider).await,
        battery_info: collect_battery_info(),
        login_users: collect_logged_in_users(provider).await,
        login_history: collect_login_history(provider).await,
        ssh_sessions: collect_ssh_sessions(provider).await,
        failed_logins: collect_failed_logins(provider).await,
        firewall_status: collect_firewall_status(provider).await,
        security_modules: collect_security_modules(provider).await,
    }
}

pub fn collect_cpu_runtime_info() -> CpuRuntimeInfo {
    CpuRuntimeInfo {
        current_freq_mhz: read_cpu_frequency_mhz(),
        governor: read_cpu_governor(),
        context_switches: read_context_switches(),
        throttle_count: read_cpu_throttle_count(),
        temperature_c: read_cpu_temperature_c(),
    }
}

pub fn collect_memory_runtime_info() -> MemoryRuntimeInfo {
    MemoryRuntimeInfo {
        pressure: read_memory_pressure(),
        page_faults: read_memory_page_faults(),
    }
}

fn cpu_model() -> Option<String> {
    let content = fs::read_to_string("/proc/cpuinfo").ok()?;
    content.lines().find_map(|line| {
        line.split_once(':').and_then(|(k, v)| {
            (k.trim() == "model name")
                .then(|| v.trim().to_string())
                .filter(|v| !v.is_empty())
        })
    })
}

fn read_cpu_frequency_mhz() -> Option<u64> {
    let khz = read_u64_file("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq")
        .or_else(|| read_u64_file("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_cur_freq"))?;
    Some((khz / 1000).max(1))
}

fn read_cpu_governor() -> Option<String> {
    let value = fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor")
        .ok()
        .map(|v| v.trim().to_string())?;
    (!value.is_empty()).then_some(value)
}

fn read_context_switches() -> Option<u64> {
    let content = fs::read_to_string("/proc/stat").ok()?;
    content.lines().find_map(|line| {
        line.strip_prefix("ctxt ")
            .and_then(|value| value.trim().parse::<u64>().ok())
    })
}

fn read_cpu_throttle_count() -> Option<u64> {
    let entries = fs::read_dir("/sys/devices/system/cpu").ok()?;
    let mut total = 0u64;
    let mut found = false;

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("cpu")
            || name[3..].is_empty()
            || !name[3..].chars().all(|value| value.is_ascii_digit())
        {
            continue;
        }
        let throttle_dir = entry.path().join("thermal_throttle");
        for file in ["core_throttle_count", "package_throttle_count"] {
            if let Some(value) = read_u64_path(&throttle_dir.join(file)) {
                total = total.saturating_add(value);
                found = true;
            }
        }
    }

    found.then_some(total)
}

fn read_cpu_temperature_c() -> Option<f64> {
    let entries = fs::read_dir("/sys/class/thermal").ok()?;
    let mut fallback = None;

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("thermal_zone") {
            continue;
        }
        let zone = entry.path();
        let Some(raw) = read_u64_path(&zone.join("temp")) else {
            continue;
        };
        let celsius = if raw > 1000 {
            raw as f64 / 1000.0
        } else {
            raw as f64
        };
        let zone_type = fs::read_to_string(zone.join("type"))
            .ok()
            .map(|value| value.to_lowercase())
            .unwrap_or_default();
        if zone_type.contains("cpu")
            || zone_type.contains("pkg")
            || zone_type.contains("x86_pkg_temp")
            || zone_type.contains("tctl")
            || zone_type.contains("soc")
        {
            return Some(celsius);
        }
        if fallback.is_none() {
            fallback = Some(celsius);
        }
    }

    fallback
}

fn cpu_cache() -> Option<String> {
    let content = fs::read_to_string("/proc/cpuinfo").ok()?;
    content.lines().find_map(|line| {
        line.split_once(':').and_then(|(k, v)| {
            (k.trim() == "cache size")
                .then(|| v.trim().to_string())
                .filter(|v| !v.is_empty())
        })
    })
}

fn read_memory_pressure() -> Option<MemoryPressureInfo> {
    let content = fs::read_to_string("/proc/pressure/memory").ok()?;
    let mut pressure = MemoryPressureInfo::default();
    let mut has_some = false;
    let mut has_full = false;

    for line in content.lines() {
        let line = line.trim();
        if line.starts_with("some ") {
            pressure.some_avg10 = parse_psi_avg(line, "avg10")?;
            pressure.some_avg60 = parse_psi_avg(line, "avg60")?;
            has_some = true;
        } else if line.starts_with("full ") {
            pressure.full_avg10 = parse_psi_avg(line, "avg10")?;
            pressure.full_avg60 = parse_psi_avg(line, "avg60")?;
            has_full = true;
        }
    }

    (has_some || has_full).then_some(pressure)
}

fn parse_psi_avg(line: &str, metric: &str) -> Option<f64> {
    let prefix = format!("{metric}=");
    line.split_whitespace().find_map(|part| {
        part.strip_prefix(&prefix)
            .and_then(|value| value.parse::<f64>().ok())
    })
}

fn read_memory_page_faults() -> Option<MemoryPageFaultInfo> {
    let content = fs::read_to_string("/proc/vmstat").ok()?;
    let mut minor = None;
    let mut major = None;

    for line in content.lines() {
        if let Some(value) = line.strip_prefix("pgfault ") {
            minor = value.trim().parse::<u64>().ok();
        } else if let Some(value) = line.strip_prefix("pgmajfault ") {
            major = value.trim().parse::<u64>().ok();
        }
    }

    Some(MemoryPageFaultInfo {
        minor: minor?,
        major: major?,
    })
}

fn read_u64_file(path: &str) -> Option<u64> {
    read_u64_path(Path::new(path))
}

fn read_u64_path(path: &Path) -> Option<u64> {
    fs::read_to_string(path)
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
}
