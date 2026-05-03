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
    pub fn new(
        provider: Arc<dyn CommandProvider>,
    ) -> (
        Self,
        mpsc::UnboundedReceiver<CollectorOutput>,
        mpsc::UnboundedSender<ConfigCommand>,
    ) {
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

        while let Some(cmd) = self.command_rx.recv().await {
            match cmd {
                ConfigCommand::ReloadPlugins(plugins) => {
                    // For now, keep it simple as requested for Phase 3.
                    // Real logic would stop existing collectors and start new ones.
                    eprintln!("Scheduler: reloading plugins: {:?}", plugins);
                }
            }
        }
    }
}
