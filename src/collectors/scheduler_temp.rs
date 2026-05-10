use crate::collectors::{Collector, CollectorOutput, RefreshStrategy, provider::CommandProvider};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

pub enum ConfigCommand {
    ReloadPlugins(Vec<String>),
    UpdateVisibility(String),
}

pub struct Scheduler {
    collectors: HashMap<String, Box<dyn Collector>>,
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

    pub fn add_collector(&mut self, collector: Box<dyn Collector>) {
        let id = collector.metadata().id.to_string();
        self.collectors.insert(id, collector);
    }

    pub async fn start(mut self) {
        let visibility_rx = self.visibility_tx.subscribe();

        // Initial spawn of all collectors
        let initial_ids: Vec<String> = self.collectors.keys().cloned().collect();
        for id in initial_ids {
            self.spawn_collector(&id, visibility_rx.clone());
        }

        while let Some(cmd) = self.command_rx.recv().await {
            match cmd {
                ConfigCommand::ReloadPlugins(enabled_ids) => {
                    // 1. Stop tasks that are no longer enabled
                    let to_stop: Vec<String> = self
                        .active_tasks
                        .keys()
                        .filter(|id| !enabled_ids.contains(id))
                        .cloned()
                        .collect();
                    for id in to_stop {
                        if let Some(token) = self.active_tasks.remove(&id) {
                            token.cancel();
                        }
                    }

                    // 2. Start tasks that are now enabled but not running
                    for id in enabled_ids {
                        if !self.active_tasks.contains_key(&id) && self.collectors.contains_key(&id)
                        {
                            self.spawn_collector(&id, visibility_rx.clone());
                        }
                    }
                }
                ConfigCommand::UpdateVisibility(tab) => {
                    let _ = self.visibility_tx.send(tab);
                }
            }
        }
    }

    fn spawn_collector(&mut self, id: &str, visibility_rx: watch::Receiver<String>) {
        let Some(collector) = self.collectors.get(id) else {
            return;
        };

        let tx = self.output_tx.clone();
        let provider = Arc::clone(&self.provider);
        let mut visibility_rx = visibility_rx;
        let token = CancellationToken::new();
        let task_token = token.clone();
        
        // We can't easily move the Box<dyn Collector> because it's shared/owned by the HashMap.
        // For Phase 4, we assume collectors are stateless and can be cloned if they implemented Clone,
        // but the trait doesn't require it. 
        // Actually, we can just use Arc<dyn Collector> instead of Box<dyn Collector> to share it.
        // I'll update the struct definition.
        
        // Wait, I already have Arc<dyn CommandProvider>. I should also have Arc<dyn Collector>.
        // Let's refactor the Scheduler to use Arc<dyn Collector>.
    }
}
