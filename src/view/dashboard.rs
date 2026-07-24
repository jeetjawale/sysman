use crate::collectors::Snapshot;

pub struct DashboardViewModel {
    pub formatted_cpu: String,
    pub formatted_mem: String,
    pub formatted_net: String,
    pub formatted_disk: String,
}

impl DashboardViewModel {
    pub fn new() -> Self {
        Self {
            formatted_cpu: String::new(),
            formatted_mem: String::new(),
            formatted_disk: String::new(),
            formatted_net: String::new(),
        }
    }

    pub fn update(&mut self, snapshot: &Snapshot, snapshot_changed: bool) {
        if snapshot_changed {
            self.formatted_cpu = format!("{:.1}%", snapshot.cpu_usage);
            let mem_used_gb = snapshot.used_memory as f64 / 1024.0 / 1024.0 / 1024.0;
            let mem_total_gb = snapshot.total_memory as f64 / 1024.0 / 1024.0 / 1024.0;
            self.formatted_mem = format!("{:.1} / {:.1} GB", mem_used_gb, mem_total_gb);
            self.formatted_disk = format!("{} disks", snapshot.disks.len());
            self.formatted_net = format!("Interfaces: {}", snapshot.network_process_rows.len());
        }
    }
}

impl Default for DashboardViewModel {
    fn default() -> Self {
        Self::new()
    }
}
