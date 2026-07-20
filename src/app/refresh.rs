use crate::app::types::{DiskScanEvent, average_gpu_metric, is_error_line, push_history_value};
use crate::app::{App, HISTORY_CAPACITY, LogSourceFilter, NetworkInterfaceView, Snapshot, Tab};
use crate::collectors::{self, RwLockExt};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Instant;

impl App {
    pub(crate) fn poll_scheduler(&mut self) -> bool {
        let mut changed = false;
        if let Some(ref mut rx) = self.scheduler_rx {
            while let Ok(output) = rx.try_recv() {
                changed = true;
                // Record error (or clear it)
                if let Some(err) = output.error {
                    self.collector_errors
                        .insert(output.collector_id.to_string(), err);
                } else {
                    self.collector_errors.remove(output.collector_id);
                }

                if let Some(payload) = output.payload {
                    match output.collector_id {
                        "containers" => {
                            if let Some(rows) = payload
                                .downcast_ref::<Vec<crate::collectors::containers::ContainerRow>>()
                            {
                                let mut snapshot = self.snapshot.write_recovered();
                                snapshot.containers = rows.clone();
                            }
                        }
                        "systemd" => {
                            if let Some(payload) =
                                payload.downcast_ref::<crate::collectors::systemd::SystemdPayload>()
                            {
                                let mut snapshot = self.snapshot.write_recovered();
                                snapshot.services = payload.rows.clone();
                                snapshot.service_state_counts = payload.counts;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        changed
    }

    pub(crate) async fn refresh(&mut self) {
        #[cfg(feature = "debug-ui")]
        let collect_start = Instant::now();

        let elapsed = self.last_refresh.elapsed().as_secs_f64().max(1.0);

        // Fast lane refresh for essential UI metrics (CPU/Mem/Network rates)
        // This uses the non-blocking sysinfo refresh.
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        self.networks.refresh(true);

        let snapshot = {
            let mut s = self.snapshot.read_recovered().clone();
            s.cpu_usage = self.sys.global_cpu_usage();
            s.used_memory = self.sys.used_memory();
            s.total_memory = self.sys.total_memory();
            s.cpu_per_core = self.sys.cpus().iter().map(|cpu| cpu.cpu_usage()).collect();
            s
        };

        // UI View Updates (Filtering/History)
        self.refresh_count += 1;

        // Process interface views for the Network tab
        let interface_addresses =
            collectors::netstat::collect_interface_addresses(self.provider.as_ref()).await;
        let interface_link_details =
            collectors::netstat::collect_interface_link_details(self.provider.as_ref()).await;
        self.interfaces =
            self.collect_interface_views(&interface_addresses, &interface_link_details, elapsed);

        #[cfg(feature = "debug-ui")]
        {
            self.ui.debug_hud.last_collect_ms = collect_start.elapsed().as_secs_f64() * 1000.0;
        }

        // History pushing
        self.push_histories(&snapshot, elapsed);

        // Update status line
        self.status_line = format!(
            "{} | CPU {:.1}% | Mem {:.1}% | RX {} / TX {}",
            snapshot.host,
            snapshot.cpu_usage,
            collectors::percentage(snapshot.used_memory, snapshot.total_memory),
            crate::ui::widgets::format_rate(self.total_rx_rate()),
            crate::ui::widgets::format_rate(self.total_tx_rate()),
        );

        // Update background jobs if on relevant tabs
        if self.active_tab == Tab::Services {
            self.refresh_selected_service_logs().await;
            self.refresh_selected_service_failure_details().await;
        }
        if self.active_tab == Tab::Logs || self.active_tab == Tab::Overview {
            // Deprecated: logs are collected in background LogsCollector now
        }
        if self.active_tab == Tab::Processes {
            self.refresh_selected_process_details().await;
        }
        if self.active_tab == Tab::Containers && self.container_view_logs {
            self.refresh_selected_container_logs().await;
        }

        self.last_refresh = Instant::now();
    }

    pub(crate) async fn refresh_selected_container_logs(&mut self) {
        let id = {
            let snapshot = self.snapshot.read_recovered();
            if snapshot.containers.is_empty() {
                return;
            }
            let index = self
                .container_scroll
                .min(snapshot.containers.len().saturating_sub(1));
            let id = snapshot.containers[index].id.clone();
            self.selection.container_logs_id = Some(id.clone());
            id
        };

        match collectors::containers::get_container_logs(self.provider.as_ref(), &id, 100).await {
            Ok(logs) => {
                self.container_logs = logs;
                self.container_logs_error = None;
            }
            Err(error) => {
                self.container_logs_error = Some(error.to_string());
            }
        }
    }

    pub(crate) fn explain_system_status(&self) -> String {
        let snapshot = self.snapshot.read_recovered();

        let mut issues = Vec::new();
        if snapshot.cpu_usage > 70.0 {
            issues.push("CPU pressure");
        }
        let mem_pct = collectors::percentage(snapshot.used_memory, snapshot.total_memory);
        if mem_pct > 80.0 {
            issues.push("High memory utilization");
        }
        if snapshot.processes.iter().any(|p| p.suspicious.is_some()) {
            issues.push("Security anomalies detected");
        }
        if self.error_spike.is_some() {
            issues.push("Recent log error surge");
        }

        if issues.is_empty() {
            "System is operating within optimal parameters. No significant anomalies detected."
                .into()
        } else {
            format!(
                "Anomalous behavior detected: {}. Recommendation: Inspect top offenders and verify recent system logs.",
                issues.join(", ")
            )
        }
    }

    pub(crate) fn collect_interface_views(
        &self,
        addresses: &BTreeMap<String, Vec<String>>,
        link_details: &BTreeMap<String, collectors::netstat::InterfaceLinkDetails>,
        elapsed: f64,
    ) -> Vec<NetworkInterfaceView> {
        let mut interfaces: Vec<_> = self
            .networks
            .iter()
            .map(|(name, data)| {
                let details = link_details.get(name).cloned().unwrap_or_default();
                NetworkInterfaceView {
                    name: name.clone(),
                    addresses: addresses
                        .get(name)
                        .map(|list| list.join(", "))
                        .unwrap_or_else(|| "-".into()),
                    state: details.state,
                    mac: details.mac,
                    mtu: details
                        .mtu
                        .map(|value| value.to_string())
                        .unwrap_or_else(|| "-".into()),
                    rx_rate: (data.received() as f64 / elapsed) as u64,
                    tx_rate: (data.transmitted() as f64 / elapsed) as u64,
                    total_rx: data.total_received(),
                    total_tx: data.total_transmitted(),
                }
            })
            .collect();

        interfaces.sort_by(|a, b| {
            (b.rx_rate + b.tx_rate)
                .cmp(&(a.rx_rate + a.tx_rate))
                .then_with(|| a.name.cmp(&b.name))
        });
        interfaces
    }

    pub(crate) fn push_histories(&mut self, snapshot: &Snapshot, elapsed: f64) {
        let total_rx_kb = self.total_rx_rate() / 1024;
        let total_tx_kb = self.total_tx_rate() / 1024;

        push_history_value(
            &mut self.histories.cpu_total,
            snapshot.cpu_usage.round() as u64,
        );
        if let Some(cpu_temp) = snapshot.cpu_runtime.temperature_c {
            push_history_value(&mut self.histories.cpu_temp, cpu_temp.round() as u64);
        }
        push_history_value(
            &mut self.histories.memory_used,
            collectors::percentage(snapshot.used_memory, snapshot.total_memory).round() as u64,
        );
        push_history_value(
            &mut self.histories.swap_used,
            collectors::percentage(snapshot.used_swap, snapshot.total_swap).round() as u64,
        );
        push_history_value(&mut self.histories.network_rx, total_rx_kb);
        push_history_value(&mut self.histories.network_tx, total_tx_kb);

        // Chart data (owned for Chart widget)
        self.histories.network_chart_rx = self
            .histories
            .network_rx
            .iter()
            .enumerate()
            .map(|(i, v)| (i as f64, *v as f64))
            .collect();
        self.histories.network_chart_tx = self
            .histories
            .network_tx
            .iter()
            .enumerate()
            .map(|(i, v)| (i as f64, *v as f64))
            .collect();

        if self.histories.per_core.len() < snapshot.cpu_per_core.len() {
            self.histories
                .per_core
                .resize_with(snapshot.cpu_per_core.len(), VecDeque::new);
        }
        for (index, usage) in snapshot.cpu_per_core.iter().enumerate() {
            push_history_value(&mut self.histories.per_core[index], usage.round() as u64);
        }

        let gpu_devices = &snapshot.gpu_runtime.devices;
        if !gpu_devices.is_empty() {
            if let Some(util) = average_gpu_metric(gpu_devices, |device| device.utilization_pct) {
                push_history_value(&mut self.histories.gpu_util, util.round() as u64);
            }
            if let Some(vram_pct) = average_gpu_metric(gpu_devices, |device| {
                match (device.memory_used_mib, device.memory_total_mib) {
                    (Some(used), Some(total)) if total > 0 => {
                        Some((used as f64 * 100.0 / total as f64).clamp(0.0, 100.0))
                    }
                    _ => None,
                }
            }) {
                push_history_value(&mut self.histories.gpu_vram, vram_pct.round() as u64);
            }
            if let Some(temp) = average_gpu_metric(gpu_devices, |device| device.temperature_c) {
                push_history_value(&mut self.histories.gpu_temp, temp.round() as u64);
            }
            if let Some(power) = average_gpu_metric(gpu_devices, |device| device.power_w) {
                push_history_value(&mut self.histories.gpu_power, power.round() as u64);
            }
            if let Some(fan) = average_gpu_metric(gpu_devices, |device| device.fan_pct) {
                push_history_value(&mut self.histories.gpu_fan, fan.round() as u64);
            }
        }

        if let Some(current) = snapshot.cpu_runtime.context_switches {
            self.context_switch_rate = self.last_context_switches.map(|previous| {
                let delta = current.saturating_sub(previous);
                (delta as f64 / elapsed.max(1.0)).round() as u64
            });
            self.last_context_switches = Some(current);
        } else {
            self.context_switch_rate = None;
            self.last_context_switches = None;
        }

        if let Some(current) = snapshot.cpu_runtime.throttle_count {
            self.throttle_events_delta = self
                .last_throttle_events
                .map(|previous| current.saturating_sub(previous));
            self.last_throttle_events = Some(current);
        } else {
            self.throttle_events_delta = None;
            self.last_throttle_events = None;
        }

        self.update_memory_diagnostics(snapshot, elapsed);
    }

    pub(crate) fn update_memory_diagnostics(&mut self, snapshot: &Snapshot, elapsed: f64) {
        if let Some(page_faults) = &snapshot.memory_runtime.page_faults {
            self.memory_page_fault_rate = self.last_page_faults.map(|previous| {
                let delta = page_faults.minor.saturating_sub(previous);
                (delta as f64 / elapsed.max(1.0)).round() as u64
            });
            self.memory_major_fault_rate = self.last_major_faults.map(|previous| {
                let delta = page_faults.major.saturating_sub(previous);
                (delta as f64 / elapsed.max(1.0)).round() as u64
            });
            self.last_page_faults = Some(page_faults.minor);
            self.last_major_faults = Some(page_faults.major);
        } else {
            self.memory_page_fault_rate = None;
            self.memory_major_fault_rate = None;
            self.last_page_faults = None;
            self.last_major_faults = None;
        }

        let mut current_memory_map = HashMap::new();
        let mut leak_rows = Vec::new();

        for process in &snapshot.processes {
            let pid = process.pid.clone();
            let current = process.memory;
            current_memory_map.insert(pid.clone(), current);

            let growth = self
                .process_memory_baseline
                .get(&pid)
                .copied()
                .map(|previous| current.saturating_sub(previous))
                .unwrap_or(0);

            let streak = self.process_growth_streaks.entry(pid.clone()).or_insert(0);
            if growth >= 1_048_576 {
                *streak = streak.saturating_add(1);
            } else {
                *streak = 0;
            }

            let growth_rate = (growth as f64 / elapsed.max(1.0)).round() as u64;
            if *streak >= 3 && growth_rate >= 512 * 1024 {
                leak_rows.push(crate::app::MemoryLeakSuspect {
                    pid,
                    name: process.name.clone(),
                    current_memory: current,
                    growth_rate,
                    streak: *streak,
                });
            }
        }

        self.process_memory_baseline = current_memory_map;
        self.process_growth_streaks
            .retain(|pid, _| self.process_memory_baseline.contains_key(pid));
        self.histories
            .process_cpu
            .retain(|pid, _| self.process_memory_baseline.contains_key(pid));
        leak_rows.sort_by(|a, b| {
            b.growth_rate
                .cmp(&a.growth_rate)
                .then_with(|| b.current_memory.cmp(&a.current_memory))
        });
        self.memory_leak_suspects = leak_rows.into_iter().take(6).collect();
    }

    pub(crate) fn total_rx_rate(&self) -> u64 {
        self.interfaces.iter().map(|iface| iface.rx_rate).sum()
    }

    pub(crate) fn total_tx_rate(&self) -> u64 {
        self.interfaces.iter().map(|iface| iface.tx_rate).sum()
    }

    pub(crate) async fn refresh_selected_service_logs(&mut self) {
        self.service_logs.clear();
        self.service_logs_error = None;

        let service = {
            let snapshot = self.snapshot.read_recovered();
            let Some(service) = self.selected_service_name(&snapshot) else {
                return;
            };
            service
        };

        match collectors::systemd::collect_service_logs(self.provider.as_ref(), &service, 8).await {
            Ok(lines) => self.service_logs = lines,
            Err(error) => self.service_logs_error = Some(error.to_string()),
        }
    }

    pub(crate) async fn refresh_selected_service_failure_details(&mut self) {
        self.service_failure_details = None;
        self.service_failure_error = None;

        let service = {
            let snapshot = self.snapshot.read_recovered();
            let Some(service) = self.selected_service_name(&snapshot) else {
                return;
            };
            service
        };

        match collectors::systemd::collect_service_failure_details(self.provider.as_ref(), &service)
            .await
        {
            Ok(details) => self.service_failure_details = Some(details),
            Err(error) => self.service_failure_error = Some(error.to_string()),
        }
    }

    pub(crate) async fn refresh_logs_view(&mut self) {
        if let LogSourceFilter::Journal | LogSourceFilter::All = self.logs_source_filter {
            let since = if self.logs_since_value.is_empty() {
                None
            } else {
                Some(self.logs_since_value.as_str())
            };
            self.logs_journal =
                collectors::logs::collect_journal_lines(self.provider.as_ref(), 200, since).await;
        }
        self.logs_syslog =
            collectors::logs::collect_syslog_lines(self.provider.as_ref(), 200).await;
        self.logs_dmesg = collectors::logs::collect_dmesg_lines(self.provider.as_ref(), 200).await;
        self.update_error_spike();
        if self.logs_autoscroll {
            self.logs_scroll = usize::MAX / 4;
        }
    }

    pub(crate) fn update_error_spike(&mut self) {
        let count = self
            .logs_journal
            .iter()
            .chain(self.logs_syslog.iter())
            .chain(self.logs_dmesg.iter())
            .filter(|line| is_error_line(line))
            .count() as u32;

        if self.error_count_history.len() >= HISTORY_CAPACITY {
            self.error_count_history.pop_front();
        }
        self.error_count_history.push_back(count);

        let len = self.error_count_history.len();
        // Need at least 4 slots before comparing halves.
        if len < 4 {
            self.error_spike = None;
            return;
        }

        let half = len / 2;
        let recent: u32 = self.error_count_history.iter().rev().take(half).sum();
        let older: u32 = self
            .error_count_history
            .iter()
            .rev()
            .skip(half)
            .take(half)
            .sum();

        let spike_threshold = (older as f64 * 2.0).max(3.0);
        self.error_spike = if recent as f64 >= spike_threshold {
            Some(format!(
                "⚠ error spike: {} errs (recent {}) vs {} errs (prev {})",
                recent, half, older, half,
            ))
        } else {
            None
        };
    }

    pub(crate) async fn refresh_selected_process_details(&mut self) {
        self.process_open_files = Ok(Vec::new());
        self.process_open_ports.clear();
        self.process_detail_error = None;
        self.process_cmdline = None;
        self.process_environ.clear();
        self.process_maps.clear();

        let pid_res = {
            let snapshot = self.snapshot.read_recovered();
            if let Some(process) = self.selected_process(&snapshot) {
                let pid_str = process.pid.clone();
                match pid_str.parse::<u32>() {
                    Ok(pid) => Ok((pid, pid_str)),
                    Err(_) => Err("Unable to parse selected PID".to_string()),
                }
            } else {
                return;
            }
        };

        let (pid, process_pid) = match pid_res {
            Ok(val) => val,
            Err(err) => {
                self.process_detail_error = Some(err);
                return;
            }
        };

        match collectors::procs::collect_open_files(pid, 8) {
            Ok(files) => self.process_open_files = Ok(files),
            Err(error) => {
                self.process_open_files = Err(error.clone());
                self.process_detail_error = Some(format!("Open files unavailable: {error}"));
            }
        }
        self.process_open_ports =
            collectors::procs::collect_open_ports(self.provider.as_ref(), pid, 8).await;

        let details = collectors::procs::collect_process_details(pid, 3);
        self.process_cmdline = Some(details.cmdline);
        self.process_environ = details.environ;
        self.process_maps = details.maps;

        let cpu_usage_opt = {
            let snapshot = self.snapshot.read_recovered();
            snapshot
                .processes
                .iter()
                .find(|p| p.pid == process_pid)
                .map(|p| p.cpu as u64)
        };
        if let Some(cpu_usage) = cpu_usage_opt {
            self.histories
                .process_cpu
                .entry(process_pid.clone())
                .or_default()
                .push_back(cpu_usage);

            let history = self.histories.process_cpu.get_mut(&process_pid).unwrap();
            if history.len() > HISTORY_CAPACITY {
                history.pop_front();
            }
        }
    }

    pub(crate) fn scan_selected_disk_dirs(&mut self) {
        if self.jobs.disk_scan_in_progress {
            self.status_line = "Disk scan already running".into();
            return;
        }
        let mount_opt = {
            let snapshot = self.snapshot.read_recovered();
            if snapshot.disks.is_empty() {
                None
            } else {
                let index = self.disk_scroll.min(snapshot.disks.len().saturating_sub(1));
                Some(snapshot.disks[index].mount.clone())
            }
        };

        let Some(mount) = mount_opt else {
            self.status_line = "No disk selected".into();
            return;
        };

        self.dir_scan_target = Some(mount.clone());
        self.jobs.disk_scan_in_progress = true;
        self.jobs.disk_scan_progress = Some("queued".into());
        self.jobs.disk_scan_started_at = Some(Instant::now());

        let depth = self.dir_scan_depth;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = std::sync::mpsc::channel::<DiskScanEvent>();
        self.jobs.disk_scan_receiver = Some(receiver);
        self.status_line = format!("Starting async disk scan for {mount} (depth {depth})");
        tokio::spawn(async move {
            let _ = sender.send(DiskScanEvent::Progress("scanning directories".into()));
            let dir_rows = collectors::storage::collect_directory_sizes_with_depth(
                provider.as_ref(),
                &mount,
                depth,
                12,
            )
            .await;
            let _ = sender.send(DiskScanEvent::Progress("scanning large files".into()));
            let large_rows =
                collectors::storage::collect_large_files(provider.as_ref(), &mount, 8).await;
            if dir_rows.is_empty() && large_rows.is_empty() {
                let _ = sender.send(DiskScanEvent::Failed(format!(
                    "No explorer data for {mount}"
                )));
            } else {
                let _ = sender.send(DiskScanEvent::Complete {
                    mount,
                    dir_rows,
                    large_rows,
                });
            }
        });
    }

    pub(crate) fn cycle_disk_scan_depth(&mut self) {
        self.dir_scan_depth = match self.dir_scan_depth {
            1 => 2,
            2 => 3,
            _ => 1,
        };
        self.scan_selected_disk_dirs();
    }

    pub(crate) fn poll_background_jobs(&mut self) -> bool {
        let mut changed = false;
        if let Some(receiver) = self.jobs.disk_scan_receiver.take() {
            let mut keep_receiver = true;
            loop {
                match receiver.try_recv() {
                    Ok(DiskScanEvent::Progress(progress)) => {
                        self.jobs.disk_scan_progress = Some(progress);
                        changed = true;
                    }
                    Ok(DiskScanEvent::Complete {
                        mount,
                        dir_rows,
                        large_rows,
                    }) => {
                        self.dir_scan_target = Some(mount.clone());
                        self.dir_scan_rows = dir_rows;
                        self.large_file_rows = large_rows;
                        self.jobs.disk_scan_in_progress = false;
                        self.jobs.disk_scan_progress = None;
                        self.jobs.disk_scan_started_at = None;
                        self.status_line = format!(
                            "Disk scan complete for {mount} (depth {}, {} dirs, {} files)",
                            self.dir_scan_depth,
                            self.dir_scan_rows.len(),
                            self.large_file_rows.len()
                        );
                        keep_receiver = false;
                        changed = true;
                    }
                    Ok(DiskScanEvent::Failed(error)) => {
                        self.jobs.disk_scan_in_progress = false;
                        self.jobs.disk_scan_progress = None;
                        self.jobs.disk_scan_started_at = None;
                        self.status_line = error;
                        keep_receiver = false;
                        changed = true;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.jobs.disk_scan_in_progress = false;
                        self.jobs.disk_scan_progress = None;
                        self.jobs.disk_scan_started_at = None;
                        self.status_line = "Disk scan worker disconnected".into();
                        keep_receiver = false;
                        changed = true;
                        break;
                    }
                }
            }
            if keep_receiver {
                self.jobs.disk_scan_receiver = Some(receiver);
            }
        }

        if let Some(receiver) = self.jobs.network_tool_receiver.take() {
            match receiver.try_recv() {
                Ok(output) => {
                    self.network_tool_output = output;
                    self.jobs.network_tool_loading = false;
                    self.status_line = "Network diagnostics complete".into();
                    changed = true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.jobs.network_tool_receiver = Some(receiver);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.jobs.network_tool_loading = false;
                    self.status_line = "Network tools worker disconnected".into();
                    changed = true;
                }
            }
        }
        changed
    }

    pub(crate) fn notify_scheduler_visibility(&self) {
        if let Some(tx) = &self.scheduler_tx {
            let label = match self.active_tab {
                Tab::Overview => "Overview",
                Tab::Cpu => "CPU",
                Tab::Memory => "Memory",
                Tab::Processes => "Processes",
                Tab::Containers => "Containers",
                Tab::Network => "Network",
                Tab::Disk => "Disk",
                Tab::Gpu => "GPU",
                Tab::Services => "Services",
                Tab::Logs => "Logs",
                Tab::Hardware => "Hardware",
                Tab::Help => "Help",
            };
            let _ = tx.send(
                crate::collectors::scheduler::ConfigCommand::UpdateVisibility(label.to_string()),
            );
        }
    }
}
