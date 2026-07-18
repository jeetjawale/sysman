pub mod processes;
pub mod network;
pub mod logs;
pub mod dashboard;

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

    pub fn update(
        &mut self,
        process_sort: crate::cli::ProcessSort,
        process_filter: &str,
        process_view: crate::app::ProcessViewMode,
        process_tree_depth: usize,
        connection_state_filter: crate::app::ConnectionStateFilter,
        logs_query: &str,
        logs_level_filter: crate::app::LogLevelFilter,
        refresh_count: u64,
        snapshot: &crate::collectors::Snapshot,
    ) {
        let span = tracing::span!(tracing::Level::TRACE, "ViewModel::update", refresh_count);
        let _enter = span.enter();
        let snapshot_changed = refresh_count != self.last_refresh_count;
        self.processes.update(
            process_sort,
            process_filter,
            process_view,
            process_tree_depth,
            snapshot,
            snapshot_changed,
        );
        self.network.update(
            connection_state_filter,
            snapshot,
            snapshot_changed,
        );
        self.logs.update(
            logs_query,
            logs_level_filter,
            snapshot,
            snapshot_changed,
        );
        self.dashboard.update(snapshot, snapshot_changed);
        self.last_refresh_count = refresh_count;
    }
}
