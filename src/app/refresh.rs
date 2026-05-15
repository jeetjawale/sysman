use crate::app::types::{DiskScanEvent, average_gpu_metric, is_error_line, push_history_value};
use crate::app::{App, HISTORY_CAPACITY, NetworkInterfaceView, Snapshot, Tab};
use crate::collectors::{self, CollectionFilter};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Instant;

impl App {
    pub(crate) fn poll_scheduler(&mut self) {
        if let Some(ref mut rx) = self.scheduler_rx {
            while let Ok(output) = rx.try_recv() {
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
                                let mut snapshot = self.snapshot.write().unwrap();
                                snapshot.containers = rows.clone();
                            }
                        }
                        "systemd" => {
                            if let Some(payload) =
                                payload.downcast_ref::<crate::collectors::systemd::SystemdPayload>()
                            {
                                let mut snapshot = self.snapshot.write().unwrap();
                                snapshot.services = payload.rows.clone();
                                snapshot.service_state_counts = payload.counts;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    pub(crate) async fn refresh(&mut self) {
        let elapsed = self.last_refresh.elapsed().as_secs_f64().max(1.0);
        let filter = CollectionFilter {
            medium_lane: self.refresh_count.is_multiple_of(5),
            slow_lane: self.refresh_count.is_multiple_of(30),
            active_tab: self.active_tab,
        };

        let current_snapshot = self.snapshot.read().unwrap().clone();
        match collectors::collect_snapshot(
            &mut self.sys,
            self.provider.as_ref(),
            self.service_state_filter,
            200,
            filter,
            Some(&current_snapshot),
            &mut self.process_cache,
        )
        .await
        {
            Ok(mut snapshot) => {
                self.refresh_count += 1;
                snapshot.processes = collectors::procs::collect_processes(
                    &self.sys,
                    200,
                    self.process_sort,
                    &mut self.process_cache,
                );
                self.service_error =
                    if snapshot.service_summary.is_none() && cfg!(target_os = "linux") {
                        Some("Service data unavailable in the current environment".into())
                    } else {
                        None
                    };

                self.networks.refresh(true);
                let interface_addresses =
                    collectors::netstat::collect_interface_addresses(self.provider.as_ref()).await;
                let interface_link_details =
                    collectors::netstat::collect_interface_link_details(self.provider.as_ref())
                        .await;
                self.interfaces = self.collect_interface_views(
                    &interface_addresses,
                    &interface_link_details,
                    elapsed,
                );
                self.connections =
                    collectors::netstat::collect_connections(self.provider.as_ref(), 200).await;
                let max_conn_scroll = self.filtered_connections().len().saturating_sub(1);
                self.connection_scroll = self.connection_scroll.min(max_conn_scroll);
                let (process_rows, process_counters) =
                    collectors::netstat::collect_process_bandwidth(
                        self.provider.as_ref(),
                        &self.network_process_counters,
                        elapsed,
                        12,
                    )
                    .await;
                self.network_process_rows = process_rows;
                self.network_process_counters = process_counters;
                let (io_rows, io_counters) =
                    collectors::storage::collect_disk_io_rates(&self.disk_io_counters, elapsed);
                self.disk_io_rows = io_rows;
                self.disk_io_counters = io_counters;
                self.smart_health_rows =
                    collectors::storage::collect_smart_health(self.provider.as_ref(), 8).await;
                self.push_histories(&snapshot, elapsed);

                self.status_line = format!(
                    "{} | CPU {:.1}% | Mem {:.1}% | RX {} / TX {}",
                    snapshot.host,
                    snapshot.cpu_usage,
                    collectors::percentage(snapshot.used_memory, snapshot.total_memory),
                    crate::ui::widgets::format_rate(self.total_rx_rate()),
                    crate::ui::widgets::format_rate(self.total_tx_rate()),
                );

                {
                    let mut shared = self.snapshot.write().unwrap();
                    *shared = snapshot;
                }

                if self.active_tab == Tab::Services {
                    self.refresh_selected_service_logs().await;
                    self.refresh_selected_service_failure_details().await;
                }
                if self.active_tab == Tab::Logs || self.active_tab == Tab::Overview {
                    self.refresh_logs_view().await;
                }
                if self.active_tab == Tab::Processes {
                    self.refresh_selected_process_details().await;
                }
                if self.active_tab == Tab::Containers && self.container_view_logs {
                    self.refresh_selected_container_logs().await;
                }
            }
            Err(error) => self.status_line = format!("Refresh failed: {error}"),
        }

        self.last_refresh = Instant::now();
    }

    pub(crate) async fn refresh_selected_container_logs(&mut self) {
        let id = {
            let snapshot = self.snapshot.read().unwrap();
            if snapshot.containers.is_empty() {
                return;
            }
            let index = self
                .container_scroll
                .min(snapshot.containers.len().saturating_sub(1));
            let id = snapshot.containers[index].id.clone();
            self.container_logs_id = Some(id.clone());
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
        let snapshot = self.snapshot.read().unwrap();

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
            let snapshot = self.snapshot.read().unwrap();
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
            let snapshot = self.snapshot.read().unwrap();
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
        self.logs_journal =
            collectors::logs::collect_journal_lines(self.provider.as_ref(), 200).await;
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

        let (pid, process_pid, snapshot_data) = {
            let snapshot = self.snapshot.read().unwrap();
            let Some(process) = self.selected_process(&snapshot) else {
                return;
            };
            let Ok(pid) = process.pid.parse::<u32>() else {
                self.process_detail_error = Some("Unable to parse selected PID".into());
                return;
            };
            (pid, process.pid.clone(), snapshot.clone())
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

        if let Some(cpu_usage) = snapshot_data
            .processes
            .iter()
            .find(|p| p.pid == process_pid)
            .map(|p| p.cpu as u64)
        {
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
        if self.disk_scan_in_progress {
            self.status_line = "Disk scan already running".into();
            return;
        }
        let snapshot = self.snapshot.read().unwrap();
        if snapshot.disks.is_empty() {
            self.status_line = "No disk selected".into();
            return;
        }
        let index = self.disk_scroll.min(snapshot.disks.len().saturating_sub(1));
        let mount = snapshot.disks[index].mount.clone();
        self.dir_scan_target = Some(mount.clone());
        self.disk_scan_in_progress = true;
        self.disk_scan_progress = Some("queued".into());
        self.disk_scan_started_at = Some(Instant::now());

        let depth = self.dir_scan_depth;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = std::sync::mpsc::channel::<DiskScanEvent>();
        self.disk_scan_receiver = Some(receiver);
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

    pub(crate) fn poll_background_jobs(&mut self) {
        let Some(receiver) = self.disk_scan_receiver.take() else {
            return;
        };

        let mut keep_receiver = true;
        loop {
            match receiver.try_recv() {
                Ok(DiskScanEvent::Progress(progress)) => {
                    self.disk_scan_progress = Some(progress);
                }
                Ok(DiskScanEvent::Complete {
                    mount,
                    dir_rows,
                    large_rows,
                }) => {
                    self.dir_scan_target = Some(mount.clone());
                    self.dir_scan_rows = dir_rows;
                    self.large_file_rows = large_rows;
                    self.disk_scan_in_progress = false;
                    self.disk_scan_progress = None;
                    self.disk_scan_started_at = None;
                    self.status_line = format!(
                        "Disk scan complete for {mount} (depth {}, {} dirs, {} files)",
                        self.dir_scan_depth,
                        self.dir_scan_rows.len(),
                        self.large_file_rows.len()
                    );
                    keep_receiver = false;
                }
                Ok(DiskScanEvent::Failed(error)) => {
                    self.disk_scan_in_progress = false;
                    self.disk_scan_progress = None;
                    self.disk_scan_started_at = None;
                    self.status_line = error;
                    keep_receiver = false;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.disk_scan_in_progress = false;
                    self.disk_scan_progress = None;
                    self.disk_scan_started_at = None;
                    self.status_line = "Disk scan worker disconnected".into();
                    keep_receiver = false;
                    break;
                }
            }
        }

        if keep_receiver {
            self.disk_scan_receiver = Some(receiver);
        }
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
