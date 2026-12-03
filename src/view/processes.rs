use crate::app::ProcessViewMode;
use crate::collectors::{ProcessRow, Snapshot};
use std::collections::{HashMap, HashSet};

pub struct ProcessesViewModel {
    pub flat_rows: Vec<ProcessRow>,
    pub flat_depths: Vec<usize>,
    pub last_sort: Option<crate::cli::ProcessSort>,
    pub last_filter: String,
    pub last_view_mode: Option<ProcessViewMode>,
    pub last_tree_depth: usize,
}

impl ProcessesViewModel {
    pub fn new() -> Self {
        Self {
            flat_rows: Vec::new(),
            flat_depths: Vec::new(),
            last_sort: None,
            last_filter: String::new(),
            last_view_mode: None,
            last_tree_depth: 0,
        }
    }
}

impl Default for ProcessesViewModel {
    fn default() -> Self {
        Self::new()
    }
}

impl ProcessesViewModel {
    pub fn update(
        &mut self,
        sort: crate::cli::ProcessSort,
        filter: &str,
        view_mode: ProcessViewMode,
        tree_depth: usize,
        snapshot: &Snapshot,
        snapshot_changed: bool,
    ) {
        let sort_changed = self.last_sort != Some(sort);
        let filter_changed = self.last_filter != filter;
        let view_mode_changed = self.last_view_mode != Some(view_mode);
        let tree_depth_changed =
            view_mode == ProcessViewMode::Tree && self.last_tree_depth != tree_depth;

        if snapshot_changed
            || sort_changed
            || filter_changed
            || view_mode_changed
            || tree_depth_changed
        {
            self.rebuild(sort, filter, view_mode, tree_depth, snapshot);
            self.last_sort = Some(sort);
            self.last_filter = filter.to_string();
            self.last_view_mode = Some(view_mode);
            self.last_tree_depth = tree_depth;
        }
    }

    fn rebuild(
        &mut self,
        sort: crate::cli::ProcessSort,
        filter: &str,
        view_mode: ProcessViewMode,
        tree_depth: usize,
        snapshot: &Snapshot,
    ) {
        let mut filtered: Vec<ProcessRow> = if filter.trim().is_empty() {
            snapshot.processes.clone()
        } else {
            let needle = filter.to_lowercase();
            snapshot
                .processes
                .iter()
                .filter(|process| process.name.to_lowercase().contains(&needle))
                .cloned()
                .collect()
        };

        self.flat_rows.clear();
        self.flat_depths.clear();

        match view_mode {
            ProcessViewMode::Tree => {
                self.rebuild_tree(filtered, sort, tree_depth);
                return;
            }
            ProcessViewMode::Flat => Self::sort_processes_owned(&mut filtered, sort),
            ProcessViewMode::User => Self::sort_by_group(&mut filtered, |p| &p.user),
            ProcessViewMode::Service => Self::sort_by_group(&mut filtered, |p| &p.service_group),
            ProcessViewMode::Container => {
                Self::sort_by_group(&mut filtered, |p| &p.container_group)
            }
        }
        self.flat_depths.resize(filtered.len(), 0);
        self.flat_rows = filtered;
    }

    fn sort_by_group(rows: &mut [ProcessRow], group: fn(&ProcessRow) -> &str) {
        let mut totals = HashMap::new();
        for row in rows.iter() {
            *totals.entry(group(row).to_owned()).or_insert(0.0) += row.cpu;
        }
        rows.sort_by(|a, b| {
            totals[group(b)]
                .total_cmp(&totals[group(a)])
                .then_with(|| group(a).cmp(group(b)))
                .then_with(|| b.cpu.total_cmp(&a.cpu))
                .then_with(|| a.name.cmp(&b.name))
        });
    }

    fn rebuild_tree(
        &mut self,
        filtered: Vec<ProcessRow>,
        sort: crate::cli::ProcessSort,
        max_depth: usize,
    ) {
        let mut children: HashMap<String, Vec<ProcessRow>> = HashMap::new();
        let mut known_pids = HashSet::new();
        for process in &filtered {
            known_pids.insert(process.pid.clone());
        }
        for process in &filtered {
            if let Some(parent) = &process.parent_pid {
                children
                    .entry(parent.clone())
                    .or_default()
                    .push(process.clone());
            }
        }

        let mut roots: Vec<ProcessRow> = filtered
            .iter()
            .filter(|process| match &process.parent_pid {
                Some(parent) => !known_pids.contains(parent),
                None => true,
            })
            .cloned()
            .collect();
        Self::sort_processes_owned(&mut roots, sort);

        let mut visited = HashSet::new();
        for root in roots {
            self.visit_tree(&root, 0, &children, &mut visited, sort, max_depth);
        }

        for process in filtered {
            if visited.insert(process.pid.clone()) {
                self.flat_rows.push(process);
                self.flat_depths.push(0);
            }
        }
    }

    fn visit_tree(
        &mut self,
        process: &ProcessRow,
        depth: usize,
        children: &HashMap<String, Vec<ProcessRow>>,
        visited: &mut HashSet<String>,
        sort: crate::cli::ProcessSort,
        max_depth: usize,
    ) {
        if !visited.insert(process.pid.clone()) {
            return;
        }
        if depth <= max_depth {
            self.flat_rows.push(process.clone());
            self.flat_depths.push(depth);
        }
        if let Some(kids) = children.get(&process.pid) {
            let mut ordered = kids.clone();
            Self::sort_processes_owned(&mut ordered, sort);
            for child in ordered {
                self.visit_tree(&child, depth + 1, children, visited, sort, max_depth);
            }
        }
    }

    fn sort_processes_owned(processes: &mut [ProcessRow], sort: crate::cli::ProcessSort) {
        match sort {
            crate::cli::ProcessSort::Cpu => {
                processes.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then_with(|| a.name.cmp(&b.name)))
            }
            crate::cli::ProcessSort::Memory => {
                processes.sort_by_key(|p| std::cmp::Reverse(p.memory))
            }
            crate::cli::ProcessSort::Pid => {
                processes.sort_by_key(|p| p.pid.parse::<u32>().unwrap_or(0))
            }
            crate::cli::ProcessSort::Name => processes.sort_by_key(|p| p.name.clone()),
            crate::cli::ProcessSort::User => processes.sort_by_key(|p| p.user.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::ProcessSort;

    #[test]
    fn collapsing_tree_hides_all_descendants_and_expanding_restores_them() {
        let processes = (1..=4)
            .map(|pid| ProcessRow {
                pid: pid.to_string(),
                parent_pid: (pid > 1).then(|| (pid - 1).to_string()),
                name: format!("process {pid}"),
                user: String::new(),
                service_group: String::new(),
                container_group: String::new(),
                cpu: 0.0,
                memory: 0,
                status: String::new(),
                suspicious: None,
            })
            .collect();
        let snapshot = Snapshot {
            processes,
            ..Snapshot::default()
        };
        let mut view = ProcessesViewModel::new();
        view.update(
            ProcessSort::Pid,
            "",
            ProcessViewMode::Tree,
            0,
            &snapshot,
            true,
        );
        assert_eq!(view.flat_rows.len(), 1);
        assert_eq!(view.flat_rows[0].pid, "1");
        view.update(
            ProcessSort::Pid,
            "",
            ProcessViewMode::Tree,
            3,
            &snapshot,
            false,
        );
        assert_eq!(view.flat_depths, [0, 1, 2, 3]);
        assert_eq!(view.flat_rows[3].pid, "4");
    }
}
