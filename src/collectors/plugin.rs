use crate::app::Tab;
use crate::collectors::Snapshot;
use crate::collectors::provider::CommandProvider;
use anyhow::Result;
use async_trait::async_trait;
use std::any::Any;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CollectorMeta {
    pub id: &'static str,
    pub tab: Option<Tab>,
    pub interval: Duration,
}

pub struct CollectorOutput {
    pub collector_id: &'static str,
    pub payload: Option<Box<dyn Any + Send + Sync>>, // None = NoChange
    pub error: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, thiserror::Error)]
pub enum CollectorError {
    #[error("Dependency missing: {0}")]
    DependencyMissing(String),
    #[error("Command failed: {cmd}, stderr: {stderr}")]
    CommandFailed { cmd: String, stderr: String },
    #[error("Parse failure: {0}")]
    ParseFailure(String),
    #[error("Collection failed: {0}")]
    CollectionFailed(String),
    #[error("Timed out after {0:?}")]
    Timeout(Duration),
}

/// Core trait for data collection components.
#[async_trait]
pub trait Collector: Send + Sync {
    /// Returns the static metadata for this collector.
    fn metadata(&self) -> CollectorMeta;

    async fn collect(
        &self,
        active_tab: Tab,
        provider: &dyn CommandProvider,
        previous: Option<&Snapshot>,
    ) -> Result<CollectorOutput, CollectorError>;

    fn is_visible(&self, active_tab: Tab) -> bool {
        active_tab == Tab::Overview || self.metadata().tab.is_none_or(|tab| tab == active_tab)
    }
}

#[derive(Debug, Clone)]
pub struct DiagnosticInfo {
    pub headline: String,
    pub details: String,
}

pub fn interpret_error(collector_id: &str, raw_error: &str) -> DiagnosticInfo {
    let raw_lower = raw_error.to_lowercase();

    let headline = if raw_lower.contains("permission denied") {
        "⚠ Permission Denied. Try running with sudo.".to_string()
    } else if (raw_lower.contains("command not found")
        || raw_lower.contains("no such file or directory"))
        && (raw_lower.contains("docker") || raw_lower.contains("podman"))
    {
        "⚠ Docker/Podman Not Found. Please install a container engine.".to_string()
    } else if raw_lower.contains("failed to connect to bus") {
        "⚠ Systemd Unavailable. Inaccessible D-Bus or non-systemd host.".to_string()
    } else {
        format!("⚠ {} Error", collector_id.to_uppercase())
    };

    DiagnosticInfo {
        headline,
        details: raw_error.to_string(),
    }
}
