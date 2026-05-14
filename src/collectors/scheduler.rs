use crate::collectors::{
    Collector, CollectorOutput, RefreshStrategy, Snapshot, provider::CommandProvider,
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

    pub async fn run(
        mut self,
        snapshot: Arc<RwLock<Snapshot>>,
        shutdown_token: CancellationToken,
    ) {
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
                            // 1. Stop tasks that are no longer enabled
                            let active_ids: Vec<String> = self.active_tasks.keys().cloned().collect();
                            for id in active_ids {
                                if !enabled_ids.contains(&id)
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

            loop {
                let active_tab = visibility_rx.borrow().clone();
                let is_visible = collector.is_visible(&active_tab);
                let interval = if is_visible {
                    normal_interval
                } else {
                    tokio::time::Duration::from_secs(30)
                };

                let mut timer = tokio::time::interval(interval);
                timer.tick().await; // Skip first immediate tick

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
                                    let mut shared = snapshot.write().unwrap();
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
                                        shared.services = p.rows.clone();
                                        shared.service_state_counts = p.counts;

                                        let mut s = last_snapshot.take().unwrap_or_default();
                                        s.services = p.rows.clone();
                                        s.service_state_counts = p.counts;
                                        last_snapshot = Some(s);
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
                        // Restart loop with new interval
                    }
                }
            }
        });
    }
}
