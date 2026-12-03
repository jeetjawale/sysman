use super::{CommandProvider, LogStats};
use crate::app::Tab;
use std::collections::HashMap;

/// Returns true if a log line looks like an error.
pub fn is_error_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("error")
        || lower.contains(" err ")
        || lower.contains("failed")
        || lower.contains("panic")
        || lower.contains("fatal")
        || lower.contains("crit")
}

/// Returns true if a log line looks like a warning.
pub fn is_warning_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("warn")
}

pub async fn collect_log_stats(provider: &dyn CommandProvider) -> LogStats {
    let journal = collect_journal_lines(provider, 100, None).await;
    let syslog = collect_syslog_lines(provider, 100).await;
    let dmesg = collect_dmesg_lines(provider, 100).await;

    summarize_logs(&journal, &syslog, &dmesg)
}

fn summarize_logs(journal: &[String], syslog: &[String], dmesg: &[String]) -> LogStats {
    let all_lines: Vec<_> = [journal, syslog, dmesg]
        .into_iter()
        .flat_map(|lines| &lines[lines.len().saturating_sub(100)..])
        .collect();

    let mut error_count = 0;
    let mut warning_count = 0;
    let mut recent_errors = Vec::new();

    for line in &all_lines {
        if is_error_line(line) {
            error_count += 1;
            if recent_errors.len() < 5 {
                recent_errors.push((*line).clone());
            }
        } else if is_warning_line(line) {
            warning_count += 1;
        }
    }

    // Spike detection logic moved from dashboard.rs/app.rs
    let (spike_detected, explanation) = if all_lines.len() >= 20 {
        let split = all_lines.len() / 2;
        let second_half: Vec<_> = all_lines[split..]
            .iter()
            .filter(|line| is_error_line(line))
            .collect();

        if second_half.len() >= 6 {
            // Heuristic: find the most common keyword in the spike
            let mut keywords = HashMap::new();
            for line in &second_half {
                for word in line.split_whitespace() {
                    let clean: String = word.chars().filter(|c| c.is_alphabetic()).collect();
                    if clean.len() > 4 {
                        *keywords.entry(clean.to_lowercase()).or_insert(0) += 1;
                    }
                }
            }
            let mut sorted: Vec<_> = keywords.into_iter().collect();
            sorted.sort_by_key(|b| std::cmp::Reverse(b.1));
            let explanation = sorted.first().map(|(w, _)| w.clone());
            (true, explanation)
        } else {
            (false, None)
        }
    } else {
        (false, None)
    };

    LogStats {
        error_count,
        warning_count,
        spike_detected,
        recent_errors,
        explanation,
    }
}

async fn run_lines(provider: &dyn CommandProvider, command: &str, args: &[&str]) -> Vec<String> {
    let Ok(output) = provider.run(command, args).await else {
        return Vec::new();
    };
    if !output.success {
        return Vec::new();
    }
    output.stdout.lines().map(|line| line.to_string()).collect()
}

pub async fn collect_journal_lines(
    provider: &dyn CommandProvider,
    limit: usize,
    since: Option<&str>,
) -> Vec<String> {
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
    let limit_str = limit.to_string();
    let mut args = vec!["-n", limit_str.as_str(), "--no-pager", "--output=short"];
    if let Some(s) = since
        && !s.is_empty()
    {
        args.push("--since");
        args.push(s);
    }
    run_lines(provider, "journalctl", &args).await
}

pub async fn collect_syslog_lines(provider: &dyn CommandProvider, limit: usize) -> Vec<String> {
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
    let mut lines = run_lines(
        provider,
        "tail",
        &["-n", &limit.to_string(), "/var/log/syslog"],
    )
    .await;
    if lines.is_empty() {
        lines = run_lines(
            provider,
            "tail",
            &["-n", &limit.to_string(), "/var/log/messages"],
        )
        .await;
    }
    lines
}

pub async fn collect_dmesg_lines(provider: &dyn CommandProvider, limit: usize) -> Vec<String> {
    run_lines(
        provider,
        "dmesg",
        &["--ctime", "--nopager", "--level=err,warn,info"],
    )
    .await
    .into_iter()
    .rev()
    .take(limit)
    .collect::<Vec<_>>()
    .into_iter()
    .rev()
    .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct LogsPayload {
    pub journal: Vec<String>,
    pub syslog: Vec<String>,
    pub dmesg: Vec<String>,
    pub stats: LogStats,
}

pub struct LogsCollector;

#[async_trait::async_trait]
impl super::Collector for LogsCollector {
    fn metadata(&self) -> super::CollectorMeta {
        super::CollectorMeta {
            id: "logs",
            tab: Some(Tab::Logs),
            interval: std::time::Duration::from_secs(3),
        }
    }

    async fn collect(
        &self,
        _: Tab,
        provider: &dyn CommandProvider,
        previous: Option<&super::Snapshot>,
    ) -> Result<super::CollectorOutput, super::CollectorError> {
        let mut journal = previous.map(|p| p.logs_journal.clone()).unwrap_or_default();
        if previous.is_none() {
            // First run: fetch last 200 lines
            journal = collect_journal_lines(provider, 200, None).await;
        } else {
            // Subsequent runs: fetch last 15s and merge/deduplicate
            let new_lines = collect_journal_lines(provider, 200, Some("15 seconds ago")).await;
            for line in new_lines {
                if !journal.contains(&line) {
                    journal.push(line);
                }
            }
            if journal.len() > 200 {
                let skip = journal.len() - 200;
                journal = journal.into_iter().skip(skip).collect();
            }
        }

        let syslog = collect_syslog_lines(provider, 200).await;
        let dmesg = collect_dmesg_lines(provider, 200).await;
        let stats = summarize_logs(&journal, &syslog, &dmesg);

        let payload = LogsPayload {
            journal,
            syslog,
            dmesg,
            stats,
        };

        Ok(super::CollectorOutput {
            collector_id: "logs",
            payload: Some(Box::new(payload) as Box<dyn std::any::Any + Send + Sync>),
            error: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::provider::{CommandOutput, MockProvider};
    use std::collections::HashMap;

    #[tokio::test]
    async fn test_collect_journal_lines_mock() {
        let mut responses = HashMap::new();
        responses.insert(
            "journalctl -n 10 --no-pager --output=short".to_string(),
            crate::collectors::provider::MockBehavior::Success(CommandOutput {
                stdout: "line 1\nline 2\nline 3".to_string(),
                stderr: "".to_string(),
                success: true,
            }),
        );

        let mock_provider = MockProvider { responses };
        let lines = collect_journal_lines(&mock_provider, 10, None).await;

        #[cfg(target_os = "linux")]
        {
            assert_eq!(lines.len(), 3);
            assert_eq!(lines[0], "line 1");
            assert_eq!(lines[1], "line 2");
            assert_eq!(lines[2], "line 3");
        }

        #[cfg(not(target_os = "linux"))]
        {
            assert!(lines.is_empty());
        }
    }

    #[test]
    fn test_error_line_detection() {
        assert!(is_error_line("System error occurred"));
        assert!(is_error_line("Failed to start service"));
        assert!(is_error_line("panic: unexpected state"));
        assert!(!is_error_line("Information: system is healthy"));
    }

    #[test]
    fn test_warning_line_detection() {
        assert!(is_warning_line("Warning: disk space is getting low"));
        assert!(is_warning_line("warn [storage]: disk full"));
        assert!(!is_warning_line("Error: disk failure"));
    }
}
