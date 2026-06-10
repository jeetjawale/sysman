use crate::app::{
    App, ConnectionStateFilter, LogLevelFilter, LogSourceFilter, ProcessViewMode, ProcessViewRow,
    Tab,
};
use crate::cli::{ProcessSort, ServiceState};
use crate::collectors::{ConnectionRow, ProcessRow, RwLockExt, Snapshot};
use regex::Regex;
use std::collections::{HashMap, HashSet};

impl App {
    pub(crate) fn cycle_process_sort(&mut self) {
        self.process_sort = match self.process_sort {
            ProcessSort::Cpu => ProcessSort::Memory,
            ProcessSort::Memory => ProcessSort::Pid,
            ProcessSort::Pid => ProcessSort::Name,
            ProcessSort::Name => ProcessSort::User,
            ProcessSort::User => ProcessSort::Cpu,
        };
    }

    pub(crate) async fn cycle_process_view(&mut self) {
        self.process_view = match self.process_view {
            ProcessViewMode::Flat => ProcessViewMode::Tree,
            ProcessViewMode::Tree => ProcessViewMode::User,
            ProcessViewMode::User => ProcessViewMode::Service,
            ProcessViewMode::Service => ProcessViewMode::Container,
            ProcessViewMode::Container => ProcessViewMode::Flat,
        };
        self.process_scroll = 0;
        self.refresh_selected_process_details().await;
    }

    pub(crate) async fn change_tree_depth(&mut self, increase: bool) {
        if self.process_view != ProcessViewMode::Tree {
            return;
        }

        let selected_pid;
        let found_index;
        let rows_len;

        {
            let snapshot = self.snapshot.read_recovered();
            selected_pid = self.selected_process(&snapshot).map(|p| p.pid.clone());

            if increase {
                self.process_tree_depth = self.process_tree_depth.saturating_add(1);
            } else {
                self.process_tree_depth = self.process_tree_depth.saturating_sub(1);
            }

            let rows = self.process_view_rows(&snapshot);
            rows_len = rows.len();

            if let Some(pid) = &selected_pid {
                let mut current_search_pid = Some(pid.clone());
                let mut tmp_found_index = None;
                while let Some(search_pid) = current_search_pid.take() {
                    if let Some(idx) = rows.iter().position(|r| r.process.pid == search_pid) {
                        tmp_found_index = Some(idx);
                        break;
                    } else {
                        if let Some(parent_pid) = snapshot
                            .processes
                            .iter()
                            .find(|p| p.pid == search_pid)
                            .and_then(|p| p.parent_pid.clone())
                        {
                            current_search_pid = Some(parent_pid);
                        }
                    }
                }
                found_index = tmp_found_index;
            } else {
                found_index = None;
            }
        }

        if let Some(idx) = found_index {
            self.process_scroll = idx;
        } else {
            self.process_scroll = self.process_scroll.min(rows_len.saturating_sub(1));
        }

        self.refresh_selected_process_details().await;
    }

    pub(crate) async fn set_tab(&mut self, tab: Tab) {
        let from = self.active_tab;
        if from == tab {
            return;
        }
        self.active_tab = tab;
        self.tab_transition = Some((from, self.animation_frame));
        self.anim_manager.start("tab_slide", 0.0, 1.0, 200);

        match tab {
            Tab::Services => {
                self.refresh_selected_service_logs().await;
                self.refresh_selected_service_failure_details().await;
            }
            Tab::Processes => {
                self.refresh_selected_process_details().await;
            }
            Tab::Logs => {
                self.refresh_logs_view().await;
            }
            _ => {}
        }

        self.notify_scheduler_visibility();
    }

    pub(crate) async fn next_tab(&mut self) {
        let next = match self.active_tab {
            Tab::Overview => Tab::Cpu,
            Tab::Cpu => Tab::Memory,
            Tab::Memory => Tab::Processes,
            Tab::Processes => Tab::Containers,
            Tab::Containers => Tab::Network,
            Tab::Network => Tab::Disk,
            Tab::Disk => Tab::Gpu,
            Tab::Gpu => Tab::Services,
            Tab::Services => Tab::Logs,
            Tab::Logs => Tab::Hardware,
            Tab::Hardware => Tab::Help,
            Tab::Help => Tab::Overview,
        };
        self.set_tab(next).await;
    }

    pub(crate) async fn previous_tab(&mut self) {
        let prev = match self.active_tab {
            Tab::Overview => Tab::Help,
            Tab::Cpu => Tab::Overview,
            Tab::Memory => Tab::Cpu,
            Tab::Processes => Tab::Memory,
            Tab::Containers => Tab::Processes,
            Tab::Network => Tab::Containers,
            Tab::Disk => Tab::Network,
            Tab::Gpu => Tab::Disk,
            Tab::Services => Tab::Gpu,
            Tab::Logs => Tab::Services,
            Tab::Hardware => Tab::Logs,
            Tab::Help => Tab::Hardware,
        };
        self.set_tab(prev).await;
    }

    pub(crate) async fn scroll_down(&mut self) {
        match self.active_tab {
            Tab::Processes => {
                let max_scroll = {
                    let snapshot = self.snapshot.read_recovered();
                    self.process_view_rows(&snapshot).len()
                }
                .saturating_sub(1);
                self.process_scroll = (self.process_scroll + 1).min(max_scroll);
                self.refresh_selected_process_details().await;
            }
            Tab::Containers => {
                let max_scroll = self
                    .snapshot
                    .read_recovered()
                    .containers
                    .len()
                    .saturating_sub(1);
                self.container_scroll = (self.container_scroll + 1).min(max_scroll);
            }
            Tab::Network => {
                let max_scroll = {
                    let snapshot = self.snapshot.read_recovered();
                    self.filtered_connections(&snapshot).len()
                }
                .saturating_sub(1);
                self.connection_scroll = (self.connection_scroll + 1).min(max_scroll);
            }
            Tab::Disk => {
                let max_scroll = self.snapshot.read_recovered().disks.len().saturating_sub(1);
                self.disk_scroll = (self.disk_scroll + 1).min(max_scroll);
            }
            Tab::Services => {
                let max_scroll = self
                    .snapshot
                    .read_recovered()
                    .services
                    .len()
                    .saturating_sub(1);
                self.service_scroll = (self.service_scroll + 1).min(max_scroll);
                self.refresh_selected_service_logs().await;
                self.refresh_selected_service_failure_details().await;
            }
            Tab::Logs => {
                self.logs_autoscroll = false;
                self.logs_scroll = self.logs_scroll.saturating_add(1);
            }
            _ => {}
        }
    }

    pub(crate) async fn scroll_up(&mut self) {
        match self.active_tab {
            Tab::Processes => {
                self.process_scroll = self.process_scroll.saturating_sub(1);
                self.refresh_selected_process_details().await;
            }
            Tab::Containers => self.container_scroll = self.container_scroll.saturating_sub(1),
            Tab::Network => self.connection_scroll = self.connection_scroll.saturating_sub(1),
            Tab::Disk => self.disk_scroll = self.disk_scroll.saturating_sub(1),
            Tab::Services => {
                self.service_scroll = self.service_scroll.saturating_sub(1);
                self.refresh_selected_service_logs().await;
                self.refresh_selected_service_failure_details().await;
            }
            Tab::Logs => {
                self.logs_autoscroll = false;
                self.logs_scroll = self.logs_scroll.saturating_sub(1);
            }
            _ => {}
        }
    }

    pub(crate) async fn scroll_top(&mut self) {
        match self.active_tab {
            Tab::Processes => {
                self.process_scroll = 0;
                self.refresh_selected_process_details().await;
            }
            Tab::Containers => self.container_scroll = 0,
            Tab::Network => self.connection_scroll = 0,
            Tab::Disk => self.disk_scroll = 0,
            Tab::Services => {
                self.service_scroll = 0;
                self.refresh_selected_service_logs().await;
                self.refresh_selected_service_failure_details().await;
            }
            Tab::Logs => {
                self.logs_autoscroll = false;
                self.logs_scroll = 0;
            }
            _ => {}
        }
    }

    pub(crate) async fn scroll_bottom(&mut self) {
        match self.active_tab {
            Tab::Processes => {
                let max_scroll = {
                    let snapshot = self.snapshot.read_recovered();
                    self.process_view_rows(&snapshot).len()
                }
                .saturating_sub(1);
                self.process_scroll = max_scroll;
                self.refresh_selected_process_details().await;
            }
            Tab::Containers => {
                self.container_scroll = self
                    .snapshot
                    .read_recovered()
                    .containers
                    .len()
                    .saturating_sub(1);
            }
            Tab::Network => {
                let snapshot = self.snapshot.read_recovered();
                self.connection_scroll =
                    self.filtered_connections(&snapshot).len().saturating_sub(1);
            }
            Tab::Disk => {
                self.disk_scroll = self.snapshot.read_recovered().disks.len().saturating_sub(1);
            }
            Tab::Services => {
                self.service_scroll = self
                    .snapshot
                    .read_recovered()
                    .services
                    .len()
                    .saturating_sub(1);
                self.refresh_selected_service_logs().await;
                self.refresh_selected_service_failure_details().await;
            }
            Tab::Logs => {
                self.logs_autoscroll = true;
                self.logs_scroll = usize::MAX / 4;
            }
            _ => {}
        }
    }

    pub(crate) fn filtered_processes<'a>(&'a self, snapshot: &'a Snapshot) -> Vec<&'a ProcessRow> {
        if self.process_filter.trim().is_empty() {
            return snapshot.processes.iter().collect();
        }

        let needle = self.process_filter.to_lowercase();
        snapshot
            .processes
            .iter()
            .filter(|process| process.name.to_lowercase().contains(&needle))
            .collect()
    }

    pub(crate) fn process_view_rows<'a>(
        &'a self,
        snapshot: &'a Snapshot,
    ) -> Vec<ProcessViewRow<'a>> {
        let mut filtered = self.filtered_processes(snapshot);
        match self.process_view {
            ProcessViewMode::Flat => {
                Self::sort_processes_slice(&mut filtered, self.process_sort);
                filtered
                    .into_iter()
                    .map(|process| ProcessViewRow { process, depth: 0 })
                    .collect()
            }
            ProcessViewMode::User => {
                let mut grouped = filtered;
                let mut user_cpu = HashMap::new();
                for p in &grouped {
                    *user_cpu.entry(p.user.clone()).or_insert(0.0) += p.cpu;
                }
                grouped.sort_by(|a, b| {
                    let a_total = user_cpu.get(&a.user).unwrap_or(&0.0);
                    let b_total = user_cpu.get(&b.user).unwrap_or(&0.0);
                    b_total
                        .total_cmp(a_total)
                        .then_with(|| a.user.cmp(&b.user))
                        .then_with(|| b.cpu.total_cmp(&a.cpu))
                        .then_with(|| a.name.cmp(&b.name))
                });
                grouped
                    .into_iter()
                    .map(|process| ProcessViewRow { process, depth: 0 })
                    .collect()
            }
            ProcessViewMode::Service => {
                let mut grouped = filtered;
                let mut service_cpu = HashMap::new();
                for p in &grouped {
                    *service_cpu.entry(p.service_group.clone()).or_insert(0.0) += p.cpu;
                }
                grouped.sort_by(|a, b| {
                    let a_total = service_cpu.get(&a.service_group).unwrap_or(&0.0);
                    let b_total = service_cpu.get(&b.service_group).unwrap_or(&0.0);
                    b_total
                        .total_cmp(a_total)
                        .then_with(|| a.service_group.cmp(&b.service_group))
                        .then_with(|| b.cpu.total_cmp(&a.cpu))
                        .then_with(|| a.name.cmp(&b.name))
                });
                grouped
                    .into_iter()
                    .map(|process| ProcessViewRow { process, depth: 0 })
                    .collect()
            }
            ProcessViewMode::Container => {
                let mut grouped = filtered;
                let mut container_cpu = HashMap::new();
                for p in &grouped {
                    *container_cpu
                        .entry(p.container_group.clone())
                        .or_insert(0.0) += p.cpu;
                }
                grouped.sort_by(|a, b| {
                    let a_total = container_cpu.get(&a.container_group).unwrap_or(&0.0);
                    let b_total = container_cpu.get(&b.container_group).unwrap_or(&0.0);
                    b_total
                        .total_cmp(a_total)
                        .then_with(|| a.container_group.cmp(&b.container_group))
                        .then_with(|| b.cpu.total_cmp(&a.cpu))
                        .then_with(|| a.name.cmp(&b.name))
                });
                grouped
                    .into_iter()
                    .map(|process| ProcessViewRow { process, depth: 0 })
                    .collect()
            }
            ProcessViewMode::Tree => self.process_tree_rows(filtered),
        }
    }

    fn process_tree_rows<'a>(&'a self, filtered: Vec<&'a ProcessRow>) -> Vec<ProcessViewRow<'a>> {
        fn visit<'a>(
            process: &'a ProcessRow,
            depth: usize,
            out: &mut Vec<ProcessViewRow<'a>>,
            children: &HashMap<String, Vec<&'a ProcessRow>>,
            visited: &mut HashSet<String>,
            sort: ProcessSort,
            max_depth: usize,
        ) {
            if !visited.insert(process.pid.clone()) {
                return;
            }
            if depth <= max_depth {
                out.push(ProcessViewRow { process, depth });
                if let Some(kids) = children.get(&process.pid) {
                    let mut ordered = kids.clone();
                    App::sort_processes_slice(&mut ordered, sort);
                    for child in ordered {
                        visit(child, depth + 1, out, children, visited, sort, max_depth);
                    }
                }
            }
        }

        let mut children: HashMap<String, Vec<&ProcessRow>> = HashMap::new();
        let mut known_pids = HashSet::new();
        for process in &filtered {
            known_pids.insert(process.pid.clone());
        }
        for process in &filtered {
            if let Some(parent) = &process.parent_pid {
                children.entry(parent.clone()).or_default().push(*process);
            }
        }

        let mut roots: Vec<&ProcessRow> = filtered
            .iter()
            .copied()
            .filter(|process| match &process.parent_pid {
                Some(parent) => !known_pids.contains(parent),
                None => true,
            })
            .collect();
        Self::sort_processes_slice(&mut roots, self.process_sort);

        let mut out = Vec::with_capacity(filtered.len());
        let mut visited = HashSet::new();
        for root in roots {
            visit(
                root,
                0,
                &mut out,
                &children,
                &mut visited,
                self.process_sort,
                self.process_tree_depth,
            );
        }

        for process in filtered {
            if visited.insert(process.pid.clone()) {
                out.push(ProcessViewRow { process, depth: 0 });
            }
        }

        out
    }

    pub(crate) fn selected_process<'a>(&'a self, snapshot: &'a Snapshot) -> Option<&'a ProcessRow> {
        let rows = self.process_view_rows(snapshot);
        if rows.is_empty() {
            return None;
        }
        let index = self.process_scroll.min(rows.len().saturating_sub(1));
        rows.get(index).map(|row| row.process)
    }

    pub(crate) fn process_view_label(&self) -> &'static str {
        match self.process_view {
            ProcessViewMode::Flat => "flat",
            ProcessViewMode::Tree => "tree",
            ProcessViewMode::User => "user",
            ProcessViewMode::Service => "service",
            ProcessViewMode::Container => "container",
        }
    }

    pub(crate) fn process_group_label<'a>(&self, process: &'a ProcessRow) -> &'a str {
        match self.process_view {
            ProcessViewMode::User => &process.user,
            ProcessViewMode::Service => &process.service_group,
            ProcessViewMode::Container => &process.container_group,
            _ => "-",
        }
    }

    pub(crate) fn selected_connection<'a>(
        &self,
        snapshot: &'a Snapshot,
    ) -> Option<&'a ConnectionRow> {
        let filtered = self.filtered_connections(snapshot);
        if filtered.is_empty() {
            return None;
        }
        let index = self.connection_scroll.min(filtered.len().saturating_sub(1));
        filtered.get(index).copied()
    }

    pub(crate) fn filtered_connections<'a>(
        &self,
        snapshot: &'a Snapshot,
    ) -> Vec<&'a ConnectionRow> {
        snapshot
            .connections
            .iter()
            .filter(|conn| self.connection_matches(conn))
            .collect()
    }

    pub(crate) fn connection_state_filter_label(&self) -> &'static str {
        match self.connection_state_filter {
            ConnectionStateFilter::All => "all",
            ConnectionStateFilter::Established => "established",
            ConnectionStateFilter::Listen => "listen",
            ConnectionStateFilter::Closing => "closing",
            ConnectionStateFilter::Suspicious => "suspicious",
        }
    }

    pub(crate) fn cycle_connection_state_filter(&mut self) {
        self.connection_state_filter = match self.connection_state_filter {
            ConnectionStateFilter::All => ConnectionStateFilter::Established,
            ConnectionStateFilter::Established => ConnectionStateFilter::Listen,
            ConnectionStateFilter::Listen => ConnectionStateFilter::Closing,
            ConnectionStateFilter::Closing => ConnectionStateFilter::Suspicious,
            ConnectionStateFilter::Suspicious => ConnectionStateFilter::All,
        };
        self.connection_scroll = 0;
    }

    fn connection_matches(&self, conn: &ConnectionRow) -> bool {
        match self.connection_state_filter {
            ConnectionStateFilter::All => true,
            ConnectionStateFilter::Established => {
                matches!(conn.state.as_str(), "ESTAB" | "ESTABLISHED")
            }
            ConnectionStateFilter::Listen => conn.state == "LISTEN",
            ConnectionStateFilter::Closing => matches!(
                conn.state.as_str(),
                "TIME_WAIT"
                    | "CLOSE_WAIT"
                    | "CLOSING"
                    | "SYN-SENT"
                    | "SYN-RECV"
                    | "FIN-WAIT-1"
                    | "FIN-WAIT-2"
                    | "LAST_ACK"
                    | "CLOSED"
            ),
            ConnectionStateFilter::Suspicious => conn.suspicious.is_some(),
        }
    }

    pub(crate) fn selected_service_name(&self, snapshot: &Snapshot) -> Option<String> {
        if snapshot.services.is_empty() {
            return None;
        }
        let index = self
            .service_scroll
            .min(snapshot.services.len().saturating_sub(1));
        snapshot
            .services
            .get(index)
            .map(|service| service.name.clone())
    }

    pub(crate) async fn cycle_service_state_filter(&mut self) {
        self.service_state_filter = match self.service_state_filter {
            ServiceState::Running => ServiceState::Failed,
            ServiceState::Failed => ServiceState::All,
            ServiceState::All => ServiceState::Running,
        };
        self.service_scroll = 0;
        self.refresh().await;
        self.refresh_selected_service_logs().await;
        self.refresh_selected_service_failure_details().await;
    }

    pub(crate) fn service_state_filter_label(&self) -> &'static str {
        match self.service_state_filter {
            ServiceState::Running => "running",
            ServiceState::Failed => "failed",
            ServiceState::All => "all",
        }
    }

    pub(crate) fn cycle_logs_level_filter(&mut self) {
        self.logs_level_filter = match self.logs_level_filter {
            LogLevelFilter::All => LogLevelFilter::Error,
            LogLevelFilter::Error => LogLevelFilter::Warn,
            LogLevelFilter::Warn => LogLevelFilter::Info,
            LogLevelFilter::Info => LogLevelFilter::All,
        };
        self.logs_scroll = 0;
    }

    pub(crate) fn logs_level_label(&self) -> &'static str {
        match self.logs_level_filter {
            LogLevelFilter::All => "all",
            LogLevelFilter::Error => "error",
            LogLevelFilter::Warn => "warn",
            LogLevelFilter::Info => "info",
        }
    }

    pub(crate) fn cycle_logs_source_filter(&mut self) {
        self.logs_source_filter = match self.logs_source_filter {
            LogSourceFilter::All => LogSourceFilter::Journal,
            LogSourceFilter::Journal => LogSourceFilter::Syslog,
            LogSourceFilter::Syslog => LogSourceFilter::Dmesg,
            LogSourceFilter::Dmesg => LogSourceFilter::All,
        };
        self.logs_scroll = 0;
    }

    pub(crate) fn logs_source_label(&self) -> &'static str {
        match self.logs_source_filter {
            LogSourceFilter::All => "all",
            LogSourceFilter::Journal => "journal",
            LogSourceFilter::Syslog => "syslog",
            LogSourceFilter::Dmesg => "dmesg",
        }
    }

    pub(crate) fn toggle_logs_autoscroll(&mut self) {
        self.logs_autoscroll = !self.logs_autoscroll;
        if self.logs_autoscroll {
            self.logs_scroll = usize::MAX / 4;
        }
    }

    pub(crate) fn navigate_logs_match(&mut self, forward: bool) {
        let query = self.logs_query.trim();
        if query.is_empty() {
            self.status_line = "Log regex is empty".into();
            return;
        }
        let Ok(regex) = Regex::new(query) else {
            self.status_line = "Invalid log regex".into();
            return;
        };

        let lines = self.filtered_log_lines_for_navigation();
        if lines.is_empty() {
            self.status_line = "No logs in current source/filter".into();
            return;
        }

        let matches: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter_map(|(idx, line)| regex.is_match(line).then_some(idx))
            .collect();
        if matches.is_empty() {
            self.status_line = "No regex matches found".into();
            return;
        }

        let current = self.logs_scroll.min(lines.len().saturating_sub(1));
        let target = if forward {
            matches
                .iter()
                .copied()
                .find(|idx| *idx > current)
                .unwrap_or(matches[0])
        } else {
            matches
                .iter()
                .copied()
                .rev()
                .find(|idx| *idx < current)
                .unwrap_or(*matches.last().unwrap())
        };
        self.logs_autoscroll = false;
        self.logs_scroll = target;
        let match_pos = matches
            .iter()
            .position(|idx| *idx == target)
            .map(|i| i + 1)
            .unwrap_or(1);
        self.status_line = format!(
            "Log match {match_pos}/{} in {}",
            matches.len(),
            self.logs_source_label()
        );
    }

    fn filtered_log_lines_for_navigation(&self) -> Vec<&String> {
        let iter: Box<dyn Iterator<Item = &String> + '_> = match self.logs_source_filter {
            LogSourceFilter::All => Box::new(
                self.logs_journal
                    .iter()
                    .chain(self.logs_syslog.iter())
                    .chain(self.logs_dmesg.iter()),
            ),
            LogSourceFilter::Journal => Box::new(self.logs_journal.iter()),
            LogSourceFilter::Syslog => Box::new(self.logs_syslog.iter()),
            LogSourceFilter::Dmesg => Box::new(self.logs_dmesg.iter()),
        };
        iter.filter(|line| crate::app::types::logs_matches_level(line, self.logs_level_filter))
            .collect()
    }

    fn sort_processes_slice(processes: &mut [&ProcessRow], sort: ProcessSort) {
        match sort {
            ProcessSort::Cpu => {
                processes.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then_with(|| a.name.cmp(&b.name)))
            }
            ProcessSort::Memory => processes.sort_by_key(|p| std::cmp::Reverse(p.memory)),
            ProcessSort::Pid => processes.sort_by_key(|p| p.pid.parse::<u32>().unwrap_or(0)),
            ProcessSort::Name => processes.sort_by_key(|p| &p.name),
            ProcessSort::User => processes.sort_by_key(|p| &p.user),
        }
    }
}
