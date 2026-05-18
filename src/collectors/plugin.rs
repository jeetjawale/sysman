use crate::collectors::Snapshot;
use crate::collectors::provider::CommandProvider;
use anyhow::Result;
use async_trait::async_trait;
use std::any::Any;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshStrategy {
    Fixed(Duration),
    #[allow(dead_code)]
    OnDemand,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CollectorMeta {
    pub id: &'static str,
    pub name: &'static str,
    pub strategy: RefreshStrategy,
    pub priority: u8,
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

    /// Optional initialization logic called when the collector is first registered.
    #[allow(dead_code)]
    #[allow(unused_variables)]
    async fn initialize(&mut self) -> Result<(), CollectorError> {
        Ok(())
    }

    /// Optional cleanup logic called before the collector is dropped.
    #[allow(dead_code)]
    async fn teardown(&mut self) {}

    /// Main collection logic. Invoked based on the defined `RefreshStrategy`.
    async fn collect(
        &self,
        provider: &dyn CommandProvider,
        previous: Option<&Snapshot>,
    ) -> Result<CollectorOutput, CollectorError>;

    /// Provides a hint to the UI on how to best render this collector's data.
    #[allow(dead_code)]
    fn view_hint(&self) -> Option<ViewHint> {
        None
    }

    /// Returns true if the collector should be in high-frequency polling mode based on the current tab.
    fn is_visible(&self, active_tab: &str) -> bool {
        // Default: visible if we are on the Overview tab or if the tab matches the collector's ID.
        active_tab == "Overview" || active_tab.to_lowercase() == self.metadata().id.to_lowercase()
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewHint {
    Gauge,
    Table,
    Sparkline,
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
