use std::sync::Arc;
use tokio::sync::mpsc;
use crate::collectors::{Collector, CollectorOutput, RefreshStrategy, provider::CommandProvider};

pub enum ConfigCommand {
    ReloadPlugins(Vec<String>),
}

pub struct Scheduler {
    collectors: Vec<Box<dyn Collector>>,
    provider: Arc<dyn CommandProvider>,
    output_tx: mpsc::UnboundedSender<CollectorOutput>,
    command_rx: mpsc::UnboundedReceiver<ConfigCommand>,
}

impl Scheduler {
    pub fn new(provider: Arc<dyn CommandProvider>) -> (Self, mpsc::UnboundedReceiver<CollectorOutput>, mpsc::UnboundedSender<ConfigCommand>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        (
            Self {
                collectors: Vec::new(),
                provider,
                output_tx: tx,
                command_rx: cmd_rx,
            },
            rx,
            cmd_tx,
        )
    }

    pub fn add_collector(&mut self, collector: Box<dyn Collector>) {
        self.collectors.push(collector);
    }

    pub async fn start(mut self) {
        self.spawn_collectors();

        let mut timer = tokio::time::interval(std::time::Duration::from_secs(60));
        loop {
            tokio::select! {
                _ = timer.tick() => {
                    // Periodic tick for scheduler maintenance if needed
                }
                Some(cmd) = self.command_rx.recv() => {
                    match cmd {
                        ConfigCommand::ReloadPlugins(_plugins) => {
                            // For now, keep it simple as requested for Phase 3.
                            // Real logic would stop existing collectors and start new ones.
                        }
                    }
                }
            }
        }
    }

    fn spawn_collectors(&mut self) {
        for collector in self.collectors.drain(..) {
            let tx = self.output_tx.clone();
            let provider = Arc::clone(&self.provider);
            
            tokio::spawn(async move {
                let meta = collector.metadata();
                let interval = match meta.strategy {
                    RefreshStrategy::Fixed(d) => d,
                    RefreshStrategy::OnDemand => return,
                };

                let mut timer = tokio::time::interval(interval);
                loop {
                    timer.tick().await;
                    if let Ok(output) = collector.collect(provider.as_ref(), None).await {
                        let _ = tx.send(output);
                    }
                }
            });
        }
    }
}
