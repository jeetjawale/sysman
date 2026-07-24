use crate::app::LogLevelFilter;
use crate::collectors::Snapshot;
use regex::Regex;

pub struct LogsViewModel {
    pub journal_rows: Vec<String>,
    pub syslog_rows: Vec<String>,
    pub dmesg_rows: Vec<String>,
    pub last_level_filter: Option<LogLevelFilter>,
    pub last_regex_query: String,
    pub compiled_regex: Option<Regex>,
}

impl LogsViewModel {
    pub fn new() -> Self {
        Self {
            journal_rows: Vec::new(),
            syslog_rows: Vec::new(),
            dmesg_rows: Vec::new(),
            last_level_filter: None,
            last_regex_query: String::new(),
            compiled_regex: None,
        }
    }

    pub fn update(
        &mut self,
        logs_query: &str,
        logs_level_filter: LogLevelFilter,
        snapshot: &Snapshot,
        snapshot_changed: bool,
    ) {
        let query_trimmed = logs_query.trim();
        let regex_changed = self.last_regex_query != query_trimmed;
        let level_changed = self.last_level_filter != Some(logs_level_filter);

        if regex_changed {
            self.compiled_regex = if query_trimmed.is_empty() {
                None
            } else {
                Regex::new(query_trimmed).ok()
            };
            self.last_regex_query = query_trimmed.to_string();
        }

        if snapshot_changed || regex_changed || level_changed {
            self.rebuild(snapshot, logs_level_filter);
            self.last_level_filter = Some(logs_level_filter);
        }
    }

    fn rebuild(&mut self, snapshot: &Snapshot, level: LogLevelFilter) {
        self.journal_rows = self.filter_lines(&snapshot.logs_journal, level);
        self.syslog_rows = self.filter_lines(&snapshot.logs_syslog, level);
        self.dmesg_rows = self.filter_lines(&snapshot.logs_dmesg, level);
    }

    fn filter_lines(&self, lines: &[String], level: LogLevelFilter) -> Vec<String> {
        lines
            .iter()
            .filter(|line| {
                if !crate::app::logs_matches_level(line, level) {
                    return false;
                }
                if let Some(regex) = &self.compiled_regex {
                    regex.is_match(line)
                } else {
                    true
                }
            })
            .cloned()
            .collect()
    }
}

impl Default for LogsViewModel {
    fn default() -> Self {
        Self::new()
    }
}
