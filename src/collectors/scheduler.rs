use crate::collectors::{
    Collector, CollectorOutput, RefreshStrategy, RwLockExt, Snapshot, provider::CommandProvider,
};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

pub enum ConfigCommand {
    ReloadPlugins(Vec<String>),
    UpdateVisibility(String),
}

pub struct Scheduler {
    collectors: HashMap<String, Arc<dyn Collector>>,
    provider: Arc<dyn CommandProvider>,
    output_tx: mpsc::UnboundedSender<CollectorOutput>,
    command_rx: mpsc::UnboundedReceiver<ConfigCommand>,
    visibility_tx: watch::Sender<String>,
    active_tasks: HashMap<String, CancellationToken>,
}

impl Scheduler {
    pub fn new(
        provider: Arc<dyn CommandProvider>,
    ) -> (
        Self,
        mpsc::UnboundedReceiver<CollectorOutput>,
        mpsc::UnboundedSender<ConfigCommand>,
    ) {
        let (tx, rx) = mpsc::unbounded_channel();
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (v_tx, _) = watch::channel("Overview".to_string());
        (
            Self {
                collectors: HashMap::new(),
                provider,
                output_tx: tx,
                command_rx: cmd_rx,
                visibility_tx: v_tx,
                active_tasks: HashMap::new(),
            },
            rx,
            cmd_tx,
        )
    }

    pub fn add_collector(&mut self, collector: Arc<dyn Collector>) {
        let id = collector.metadata().id.to_string();
        self.collectors.insert(id, collector);
    }

    pub async fn run(mut self, snapshot: Arc<RwLock<Snapshot>>, shutdown_token: CancellationToken) {
        let visibility_rx = self.visibility_tx.subscribe();

        // Initial spawn of all collectors
        let initial_ids: Vec<String> = self.collectors.keys().cloned().collect();
        for id in initial_ids {
            self.spawn_collector(&id, Arc::clone(&snapshot), visibility_rx.clone());
        }

        loop {
            tokio::select! {
                _ = shutdown_token.cancelled() => {
                    // Cancel all active tasks
                    for (_, token) in self.active_tasks.drain() {
                        token.cancel();
                    }
                    break;
                }
                cmd = self.command_rx.recv() => {
                    let Some(cmd) = cmd else { break; };
                    match cmd {
                        ConfigCommand::ReloadPlugins(enabled_ids) => {
                            // 1. Stop tasks that are no longer enabled (except core and logs)
                            let active_ids: Vec<String> = self.active_tasks.keys().cloned().collect();
                            for id in active_ids {
                                if id != "core" && id != "logs"
                                    && !enabled_ids.contains(&id)
                                    && let Some(token) = self.active_tasks.remove(&id)
                                {
                                    token.cancel();
                                }
                            }
                            // 2. Start tasks that are now enabled but not running
                            for id in enabled_ids {
                                if !self.active_tasks.contains_key(&id) && self.collectors.contains_key(&id)
                                {
                                    self.spawn_collector(&id, Arc::clone(&snapshot), visibility_rx.clone());
                                }
                            }
                        }
                        ConfigCommand::UpdateVisibility(tab) => {
                            let _ = self.visibility_tx.send(tab);
                        }
                    }
                }
            }
        }
    }

    fn spawn_collector(
        &mut self,
        id: &str,
        snapshot: Arc<RwLock<Snapshot>>,
        visibility_rx: watch::Receiver<String>,
    ) {
        let Some(collector) = self.collectors.get(id).cloned() else {
            return;
        };

        let tx = self.output_tx.clone();
        let provider = Arc::clone(&self.provider);
        let mut visibility_rx = visibility_rx;
        let token = CancellationToken::new();
        let task_token = token.clone();

        self.active_tasks.insert(id.to_string(), token);

        tokio::spawn(async move {
            let meta = collector.metadata();
            let normal_interval = match meta.strategy {
                RefreshStrategy::Fixed(d) => d,
                RefreshStrategy::OnDemand => return,
            };

            let mut last_snapshot: Option<Snapshot> = None;

            let mut current_is_visible = collector.is_visible(&visibility_rx.borrow());
            let mut current_interval = if current_is_visible {
                normal_interval
            } else {
                tokio::time::Duration::from_secs(30)
            };

            let mut timer = tokio::time::interval(current_interval);
            // Don't tick immediately on creation to avoid rapid polling during startup/tabs.
            timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

            loop {
                tokio::select! {
                    _ = task_token.cancelled() => {
                        break;
                    }
                    _ = timer.tick() => {
                        let output = collector.collect(provider.as_ref(), last_snapshot.as_ref()).await;
                        match output {
                            Ok(out) => {
                                // Update local snapshot for next diff AND shared snapshot
                                if let Some(ref payload) = out.payload {
                                    let mut shared = snapshot.write_recovered();
                                    if out.collector_id == "containers"
                                        && let Some(rows) = payload.downcast_ref::<Vec<crate::collectors::containers::ContainerRow>>()
                                    {
                                        shared.containers = rows.clone();

                                        let mut s = last_snapshot.take().unwrap_or_default();
                                        s.containers = rows.clone();
                                        last_snapshot = Some(s);
                                    } else if out.collector_id == "systemd"
                                        && let Some(p) = payload
                                            .downcast_ref::<crate::collectors::systemd::SystemdPayload>()
                                    {
                                        let summary = p.counts.map(|counts| crate::collectors::ServiceSummary {
                                            running: counts.running,
                                            failed: counts.failed,
                                        });
                                        shared.services = p.rows.clone();
                                        shared.service_state_counts = p.counts;
                                        shared.service_summary = summary;

                                        let mut s = last_snapshot.take().unwrap_or_default();
                                        s.services = p.rows.clone();
                                        s.service_state_counts = p.counts;
                                        s.service_summary = summary;
                                        last_snapshot = Some(s);
                                    } else if out.collector_id == "logs"
                                        && let Some(p) = payload
                                            .downcast_ref::<crate::collectors::logs::LogsPayload>()
                                    {
                                        shared.logs_journal = p.journal.clone();
                                        shared.logs_syslog = p.syslog.clone();
                                        shared.logs_dmesg = p.dmesg.clone();
                                        shared.log_stats = p.stats.clone();

                                        let mut s = last_snapshot.take().unwrap_or_default();
                                        s.logs_journal = p.journal.clone();
                                        s.logs_syslog = p.syslog.clone();
                                        s.logs_dmesg = p.dmesg.clone();
                                        s.log_stats = p.stats.clone();
                                        last_snapshot = Some(s);
                                    } else if out.collector_id == "core"
                                        && let Some(snapshot_update) = payload.downcast_ref::<Snapshot>()
                                    {
                                        // Update ALL core fields in the shared snapshot
                                        shared.host = snapshot_update.host.clone();
                                        shared.uptime = snapshot_update.uptime;
                                        shared.os = snapshot_update.os.clone();
                                        shared.kernel = snapshot_update.kernel.clone();
                                        shared.cpu_usage = snapshot_update.cpu_usage;
                                        shared.cpu_cores = snapshot_update.cpu_cores;
                                        shared.cpu_per_core = snapshot_update.cpu_per_core.clone();
                                        shared.used_memory = snapshot_update.used_memory;
                                        shared.total_memory = snapshot_update.total_memory;
                                        shared.available_memory = snapshot_update.available_memory;
                                        shared.cached_memory = snapshot_update.cached_memory;
                                        shared.used_swap = snapshot_update.used_swap;
                                        shared.total_swap = snapshot_update.total_swap;
                                        shared.process_count = snapshot_update.process_count;
                                        shared.load_average = snapshot_update.load_average.clone();
                                        shared.processes = snapshot_update.processes.clone();
                                        shared.disks = snapshot_update.disks.clone();
                                        shared.gpu_runtime = snapshot_update.gpu_runtime.clone();
                                        shared.cpu_runtime = snapshot_update.cpu_runtime.clone();
                                        shared.memory_runtime = snapshot_update.memory_runtime.clone();
                                        shared.connections = snapshot_update.connections.clone();
                                        shared.network_process_rows = snapshot_update.network_process_rows.clone();
                                        shared.disk_io_rows = snapshot_update.disk_io_rows.clone();
                                        shared.smart_health_rows = snapshot_update.smart_health_rows.clone();
                                        shared.log_stats = snapshot_update.log_stats.clone();
                                        shared.logs_journal = snapshot_update.logs_journal.clone();
                                        shared.logs_syslog = snapshot_update.logs_syslog.clone();
                                        shared.logs_dmesg = snapshot_update.logs_dmesg.clone();
                                        shared.hardware = snapshot_update.hardware.clone();

                                        last_snapshot = Some(snapshot_update.clone());
                                    }
                                }
                                let _ = tx.send(out);
                            }
                            Err(e) => {
                                // Send error output so UI can display it
                                let _ = tx.send(CollectorOutput {
                                    collector_id: meta.id,
                                    payload: None,
                                    error: Some(e.to_string()),
                                });
                            }
                        }
                    }
                    _ = visibility_rx.changed() => {
                        let is_visible = {
                            let val = visibility_rx.borrow_and_update();
                            collector.is_visible(&val)
                        };
                        if is_visible != current_is_visible {
                            current_is_visible = is_visible;
                            let new_interval = if current_is_visible {
                                normal_interval
                            } else {
                                tokio::time::Duration::from_secs(30)
                            };

                            if new_interval != current_interval {
                                current_interval = new_interval;
                                let mut new_timer = tokio::time::interval(current_interval);
                                // Skip the immediate first tick of the new interval to prevent rapid-fire polling
                                new_timer.tick().await;
                                timer = new_timer;
                            }
                        }
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::provider::CommandProvider;
    use crate::collectors::{
        CollectorError, CollectorMeta, CollectorOutput, RefreshStrategy, Snapshot,
    };
    use async_trait::async_trait;
    use std::time::Duration;
    use tokio::time::timeout;

    struct MockCollector {
        id: &'static str,
    }

    #[async_trait]
    impl Collector for MockCollector {
        fn metadata(&self) -> CollectorMeta {
            CollectorMeta {
                id: self.id,
                name: self.id,
                strategy: RefreshStrategy::Fixed(Duration::from_millis(10)),
                priority: 1,
            }
        }
        async fn collect(
            &self,
            _: &dyn CommandProvider,
            _: Option<&Snapshot>,
        ) -> Result<CollectorOutput, CollectorError> {
            Ok(CollectorOutput {
                collector_id: self.id,
                payload: None,
                error: None,
            })
        }
    }

    struct MockProvider;
    #[async_trait]
    impl CommandProvider for MockProvider {
        async fn run(
            &self,
            _command: &str,
            _args: &[&str],
        ) -> anyhow::Result<crate::collectors::provider::CommandOutput> {
            Ok(crate::collectors::provider::CommandOutput::default())
        }
    }

    #[tokio::test]
    async fn test_scheduler_visibility_update() {
        let provider = Arc::new(MockProvider);
        let (mut scheduler, mut output_rx, _cmd_tx) = Scheduler::new(provider);

        let collector = Arc::new(MockCollector { id: "test" });
        scheduler.add_collector(collector.clone());

        let snapshot = Arc::new(RwLock::new(Snapshot::default()));
        let shutdown_token = CancellationToken::new();
        let shutdown_token_clone = shutdown_token.clone();

        let visibility_tx = scheduler.visibility_tx.clone();

        let _handle = tokio::spawn(async move {
            scheduler.run(snapshot, shutdown_token_clone).await;
        });

        // Initially visible (Overview)
        let first = timeout(Duration::from_millis(100), output_rx.recv()).await;
        assert!(first.is_ok());

        // Change visibility to something else (e.g. "Other")
        visibility_tx.send("Other".to_string()).unwrap();

        // Stable timer: changing interval no longer triggers an immediate tick.
        // It will just wait for the next scheduled tick (which is now 30s away).
        let second = timeout(Duration::from_millis(100), output_rx.recv()).await;
        assert!(
            second.is_err(),
            "Should timeout because interval is now 30s and stable"
        );

        // Change back to visible ("test")
        visibility_tx.send("test".to_string()).unwrap();
        // Since we missed the fast ticks while invisible, and MissedTickBehavior is Delay,
        // it should tick relative to the switch time.
        let third = timeout(Duration::from_millis(100), output_rx.recv()).await;
        assert!(
            third.is_ok(),
            "Should collect quickly after becoming visible due to interval reset"
        );

        shutdown_token.cancel();
    }

    #[tokio::test]
    async fn test_scheduler_updates_fields() {
        let provider = Arc::new(MockProvider);
        let (mut scheduler, mut output_rx, _cmd_tx) = Scheduler::new(provider);

        struct MockCoreCollector;
        #[async_trait]
        impl Collector for MockCoreCollector {
            fn metadata(&self) -> CollectorMeta {
                CollectorMeta {
                    id: "core",
                    name: "core",
                    strategy: RefreshStrategy::Fixed(Duration::from_millis(10)),
                    priority: 1,
                }
            }
            async fn collect(
                &self,
                _: &dyn CommandProvider,
                _: Option<&Snapshot>,
            ) -> Result<CollectorOutput, CollectorError> {
                let mut snapshot = Snapshot::default();
                snapshot.hardware.cpu_model = "Mocked CPU".to_string();
                Ok(CollectorOutput {
                    collector_id: "core",
                    payload: Some(Box::new(snapshot)),
                    error: None,
                })
            }
        }

        scheduler.add_collector(Arc::new(MockCoreCollector));
        let snapshot = Arc::new(RwLock::new(Snapshot::default()));
        let snapshot_clone = snapshot.clone();
        let shutdown_token = CancellationToken::new();
        let shutdown_token_clone = shutdown_token.clone();

        let _handle = tokio::spawn(async move {
            scheduler.run(snapshot_clone, shutdown_token_clone).await;
        });

        // Wait for first collector output
        let _ = timeout(Duration::from_millis(200), output_rx.recv())
            .await
            .unwrap();

        // Verify hardware field is updated in scheduler run snapshot
        {
            let shared = snapshot.read_recovered();
            assert_eq!(shared.hardware.cpu_model, "Mocked CPU");
        }

        shutdown_token.cancel();
    }
}
