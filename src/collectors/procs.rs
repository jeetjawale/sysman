use super::CommandProvider;
use crate::cli::ProcessSort;
use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use sysinfo::System;

#[derive(Debug, Clone, PartialEq)]
pub struct ProcessMetadata {
    pub service_group: String,
    pub container_group: String,
    pub suspicious: Option<String>,
    pub start_time: u64,
}

#[derive(Default)]
pub struct ProcessCache {
    pub metadata: HashMap<u32, ProcessMetadata>,
}

impl ProcessCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cleanup(&mut self, active_pids: &HashSet<u32>) {
        self.metadata.retain(|pid, _| active_pids.contains(pid));
    }
}

/// A single process row for display.
#[derive(Debug, Clone)]
pub struct ProcessRow {
    pub pid: String,
    pub parent_pid: Option<String>,
    pub user: String,
    pub service_group: String,
    pub container_group: String,
    pub name: String,
    pub cpu: f32,
    pub memory: u64,
    pub status: String,
    /// Non-None when the process looks suspicious, contains a short reason string.
    pub suspicious: Option<String>,
}

pub struct ProcessDetails {
    pub cmdline: String,
    pub environ: Vec<String>,
    pub maps: Vec<String>,
}

/// Collect the top `limit` processes sorted by `sort`.
pub fn collect_processes(
    system: &System,
    limit: usize,
    sort: ProcessSort,
    cache: &mut ProcessCache,
) -> Vec<ProcessRow> {
    // 1. Cleanup cache for terminated processes
    let active_pids: HashSet<u32> = system.processes().keys().map(|p| p.as_u32()).collect();
    cache.cleanup(&active_pids);

    let mut processes: Vec<_> = system.processes().iter().collect();
    match sort {
        ProcessSort::Cpu => processes.sort_by(|a, b| {
            b.1.cpu_usage()
                .total_cmp(&a.1.cpu_usage())
                .then_with(|| a.1.name().cmp(b.1.name()))
        }),
        ProcessSort::Memory => processes.sort_by_key(|(_, process)| Reverse(process.memory())),
        ProcessSort::Pid => processes.sort_by_key(|(pid, _)| pid.as_u32()),
        ProcessSort::Name => processes.sort_by(|a, b| a.1.name().cmp(b.1.name())),
        ProcessSort::User => processes.sort_by(|a, b| {
            a.1.user_id()
                .map(|u| u.to_string())
                .unwrap_or_else(|| "unknown".into())
                .cmp(
                    &b.1.user_id()
                        .map(|u| u.to_string())
                        .unwrap_or_else(|| "unknown".into()),
                )
        }),
    }

    processes
        .into_iter()
        .take(limit)
        .map(|(pid, process)| {
            let pid_u32 = pid.as_u32();
            let start_time = process.start_time();

            let metadata = if let Some(cached) = cache.metadata.get(&pid_u32)
                && cached.start_time == start_time
            {
                cached.clone()
            } else {
                let (service_group, container_group) = linux_process_groups(pid_u32);
                let name = process.name().to_string_lossy().to_string();
                let suspicious = check_suspicious_process(pid_u32, &name);
                let meta = ProcessMetadata {
                    service_group,
                    container_group,
                    suspicious,
                    start_time,
                };
                cache.metadata.insert(pid_u32, meta.clone());
                meta
            };

            let name = process.name().to_string_lossy().to_string();
            ProcessRow {
                pid: pid.to_string(),
                parent_pid: process.parent().map(|ppid| ppid.to_string()),
                user: process
                    .user_id()
                    .map(|uid| format!("{uid:?}"))
                    .unwrap_or_else(|| "-".into()),
                service_group: metadata.service_group,
                container_group: metadata.container_group,
                name,
                cpu: process.cpu_usage(),
                memory: process.memory(),
                status: format!("{:?}", process.status()),
                suspicious: metadata.suspicious,
            }
        })
        .collect()
}

pub fn collect_open_files(pid: u32, limit: usize) -> Result<Vec<String>, String> {
    let path = format!("/proc/{pid}/fd");
    let entries = fs::read_dir(path).map_err(|error| error.to_string())?;

    let mut set = BTreeSet::new();
    for entry in entries.flatten() {
        if let Ok(target) = fs::read_link(entry.path()) {
            let value = target.to_string_lossy().to_string();
            if value.is_empty() {
                continue;
            }
            set.insert(value);
        }
    }
    Ok(set.into_iter().take(limit).collect())
}

pub async fn collect_open_ports(
    provider: &dyn CommandProvider,
    pid: u32,
    limit: usize,
) -> Vec<String> {
    let output = provider.run("ss", &["-tunapH"]).await;
    let Ok(output) = output else {
        return Vec::new();
    };
    if !output.success {
        return Vec::new();
    }

    let needle = format!("pid={pid},");
    let mut rows = Vec::new();
    for line in output.stdout.lines() {
        if !line.contains(&needle) {
            continue;
        }
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 6 {
            rows.push(line.to_string());
            continue;
        }
        rows.push(format!(
            "{} {} {} -> {}",
            cols[0], cols[1], cols[4], cols[5]
        ));
    }
    rows.into_iter().take(limit).collect()
}

pub fn collect_process_details(pid: u32, limit: usize) -> ProcessDetails {
    ProcessDetails {
        cmdline: read_cmdline(pid),
        environ: read_environ(pid, limit),
        maps: read_maps(pid, limit),
    }
}

fn read_cmdline(pid: u32) -> String {
    if let Ok(content) = fs::read(format!("/proc/{pid}/cmdline")) {
        return String::from_utf8_lossy(&content)
            .split('\0')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
    }
    "-".into()
}

fn read_environ(pid: u32, limit: usize) -> Vec<String> {
    let mut vars = Vec::new();
    if let Ok(content) = fs::read_to_string(format!("/proc/{pid}/environ")) {
        for line in content.split('\0').filter(|s| !s.is_empty()).take(limit) {
            vars.push(line.to_string());
        }
    }
    vars
}

fn read_maps(pid: u32, limit: usize) -> Vec<String> {
    let mut regions = Vec::new();
    if let Ok(content) = fs::read_to_string(format!("/proc/{pid}/maps")) {
        for line in content.lines().take(limit) {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 6 {
                regions.push(format!("{} {}", parts[0], parts[5]));
            }
        }
    }
    regions
}

fn linux_process_groups(pid: u32) -> (String, String) {
    if !cfg!(target_os = "linux") {
        return ("-".into(), "-".into());
    }

    let path = format!("/proc/{pid}/cgroup");
    let Ok(content) = fs::read_to_string(path) else {
        return ("-".into(), "-".into());
    };

    let mut service = None;
    let mut container = None;

    for line in content.lines() {
        let mut parts = line.splitn(3, ':');
        let _hier = parts.next();
        let _controllers = parts.next();
        let Some(cgroup_path) = parts.next() else {
            continue;
        };

        let tokens: Vec<&str> = cgroup_path
            .split('/')
            .filter(|token| !token.is_empty())
            .collect();
        for token in &tokens {
            if service.is_none() && token.ends_with(".service") {
                service = Some((*token).to_string());
            }

            if container.is_none() {
                // 1. Check for standard container engine prefixes in systemd scopes
                for prefix in &[
                    "docker-",
                    "crio-",
                    "libpod-",
                    "cri-containerd-",
                    "machine.slice-",
                ] {
                    if token.starts_with(prefix) {
                        let trimmed = token
                            .trim_start_matches(prefix)
                            .trim_end_matches(".scope")
                            .trim_end_matches(".service");
                        container = Some(short_container_id(trimmed));
                        break;
                    }
                }
            }

            if container.is_none() {
                // 2. Look for exactly 64 hex chars (standard container ID)
                if token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit()) {
                    container = Some(short_container_id(token));
                } else if token.len() > 64 {
                    // 3. Fallback: Try to find a contiguous 64-char hex string inside the token
                    //    (Handles deeply nested or prefixed cgroup paths like kubepods-...)
                    for i in 0..=token.len().saturating_sub(64) {
                        let slice = &token[i..i + 64];
                        if slice.chars().all(|c| c.is_ascii_hexdigit()) {
                            container = Some(short_container_id(slice));
                            break;
                        }
                    }
                }
            }

            if container.is_none() && is_probable_container_id(token) {
                container = Some(short_container_id(token));
            }
        }
    }

    (
        service.unwrap_or_else(|| "-".into()),
        container.unwrap_or_else(|| "-".into()),
    )
}

pub fn find_top_offenders(processes: &[ProcessRow]) -> (Option<ProcessRow>, Option<ProcessRow>) {
    let cpu = processes
        .iter()
        .max_by(|a, b| a.cpu.total_cmp(&b.cpu))
        .cloned();
    let mem = processes.iter().max_by_key(|p| p.memory).cloned();
    (cpu, mem)
}

fn is_probable_container_id(token: &str) -> bool {
    let len = token.len();
    len >= 12 && token.chars().all(|ch| ch.is_ascii_hexdigit())
}

fn short_container_id(value: &str) -> String {
    value.chars().take(12).collect()
}

// ---------------------------------------------------------------------------
// Suspicious process heuristics
// ---------------------------------------------------------------------------

/// Check a process for suspicious indicators via /proc only (no subprocesses).
///
/// Returns `Some(reason)` for the first matching heuristic, `None` if clean.
pub fn check_suspicious_process(pid: u32, name: &str) -> Option<String> {
    let exe_path = fs::read_link(format!("/proc/{pid}/exe"));

    // 1. Exe has been deleted from disk since the process started.
    if let Ok(ref path) = exe_path {
        let path_str = path.to_string_lossy();
        if path_str.ends_with(" (deleted)") {
            return Some("exe deleted".into());
        }
    }

    // 2. Process was launched from a world-writable / temp directory.
    if let Ok(ref path) = exe_path {
        let path_str = path.to_string_lossy();
        for prefix in &["/tmp/", "/dev/shm/", "/var/tmp/", "/run/shm/"] {
            if path_str.starts_with(prefix) {
                return Some(format!("launched from {}", prefix.trim_end_matches('/')));
            }
        }
    }

    // 3. Process name mismatches the exe basename (masquerading).
    //    Skip kernel threads (no exe) and short names (common false positives).
    if name.len() >= 4
        && let Ok(ref path) = exe_path
        && let Some(exe_base) = path.file_name()
    {
        let exe_name = exe_base.to_string_lossy();
        // Allow prefix match (e.g. "python" vs "python3.11")
        if !exe_name.starts_with(name) && !name.starts_with(exe_name.as_ref()) {
            return Some(format!("name '{}' != exe '{}'", name, exe_name));
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_process_cache_cleanup() {
        let mut cache = ProcessCache::new();
        cache.metadata.insert(
            1,
            ProcessMetadata {
                service_group: "s1".into(),
                container_group: "c1".into(),
                suspicious: None,
                start_time: 100,
            },
        );
        cache.metadata.insert(
            2,
            ProcessMetadata {
                service_group: "s2".into(),
                container_group: "c2".into(),
                suspicious: None,
                start_time: 200,
            },
        );

        let mut active = HashSet::new();
        active.insert(1);
        cache.cleanup(&active);

        assert!(cache.metadata.contains_key(&1));
        assert!(!cache.metadata.contains_key(&2));
    }
}
