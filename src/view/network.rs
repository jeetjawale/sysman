use crate::app::ConnectionStateFilter;
use crate::collectors::Snapshot;
use crate::collectors::netstat::ConnectionRow;

pub struct NetworkViewModel {
    pub filtered_connections: Vec<ConnectionRow>,
    pub last_state_filter: Option<ConnectionStateFilter>,
}

impl NetworkViewModel {
    pub fn new() -> Self {
        Self {
            filtered_connections: Vec::new(),
            last_state_filter: None,
        }
    }

    pub fn update(
        &mut self,
        connection_state_filter: ConnectionStateFilter,
        snapshot: &Snapshot,
        snapshot_changed: bool,
    ) {
        let filter_changed = self.last_state_filter != Some(connection_state_filter);

        if snapshot_changed || filter_changed {
            self.rebuild(connection_state_filter, snapshot);
            self.last_state_filter = Some(connection_state_filter);
        }
    }

    fn rebuild(&mut self, connection_state_filter: ConnectionStateFilter, snapshot: &Snapshot) {
        self.filtered_connections = snapshot
            .connections
            .iter()
            .filter(|conn| match connection_state_filter {
                ConnectionStateFilter::All => true,
                ConnectionStateFilter::Established => conn.state == "ESTABLISHED",
                ConnectionStateFilter::Listen => conn.state == "LISTEN",
                ConnectionStateFilter::Closing => {
                    conn.state == "CLOSE_WAIT"
                        || conn.state == "TIME_WAIT"
                        || conn.state == "FIN_WAIT1"
                        || conn.state == "FIN_WAIT2"
                }
                ConnectionStateFilter::Suspicious => conn.suspicious.is_some(),
            })
            .cloned()
            .collect();
    }
}

impl Default for NetworkViewModel {
    fn default() -> Self {
        Self::new()
    }
}
