pub mod dashboard;
pub mod logs;
pub mod network;
pub mod processes;

pub struct ViewModel {
    pub processes: processes::ProcessesViewModel,
    pub network: network::NetworkViewModel,
    pub logs: logs::LogsViewModel,
    pub dashboard: dashboard::DashboardViewModel,
    pub last_refresh_count: u64,
}

impl ViewModel {
    pub fn new() -> Self {
        Self {
            processes: processes::ProcessesViewModel::new(),
            network: network::NetworkViewModel::new(),
            logs: logs::LogsViewModel::new(),
            dashboard: dashboard::DashboardViewModel::new(),
            last_refresh_count: u64::MAX,
        }
    }
}

impl Default for ViewModel {
    fn default() -> Self {
        Self::new()
    }
}

impl ViewModel {
    pub fn update(
        &mut self,
        ui: &crate::app::UiState,
        refresh_count: u64,
        snapshot: &crate::collectors::Snapshot,
    ) {
        let span = tracing::span!(tracing::Level::TRACE, "ViewModel::update", refresh_count);
        let _enter = span.enter();
        let snapshot_changed = refresh_count != self.last_refresh_count;
        self.processes.update(
            ui.process_sort,
            &ui.process_filter,
            ui.process_view,
            ui.process_tree_depth,
            snapshot,
            snapshot_changed,
        );
        self.network
            .update(ui.connection_state_filter, snapshot, snapshot_changed);
        self.logs.update(
            &ui.logs_query,
            ui.logs_level_filter,
            snapshot,
            snapshot_changed,
        );
        self.dashboard.update(snapshot, snapshot_changed);
        self.last_refresh_count = refresh_count;
    }
}
