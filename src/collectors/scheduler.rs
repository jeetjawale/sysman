use crate::collectors::{Collector, CollectorOutput, RefreshStrategy, provider::CommandProvider};
use std::sync::Arc;
use tokio::sync::{mpsc, watch};

pub enum ConfigCommand {
    ReloadPlugins(Vec<String>),
    UpdateVisibility(String),
}

pub struct Scheduler {
    collectors: Vec<Box<dyn Collector>>,
    provider: Arc<dyn CommandProvider>,
    output_tx: mpsc::UnboundedSender<CollectorOutput>,
    command_rx: mpsc::UnboundedReceiver<ConfigCommand>,
    visibility_tx: watch::Sender<String>,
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
                collectors: Vec::new(),
                provider,
                output_tx: tx,
                command_rx: cmd_rx,
                visibility_tx: v_tx,
            },
            rx,
            cmd_tx,
        )
    }

    pub fn add_collector(&mut self, collector: Box<dyn Collector>) {
        self.collectors.push(collector);
    }

    pub async fn start(mut self) {
        let visibility_rx = self.visibility_tx.subscribe();

        for collector in self.collectors.drain(..) {
            let tx = self.output_tx.clone();
            let provider = Arc::clone(&self.provider);
            let mut visibility_rx = visibility_rx.clone();

            tokio::spawn(async move {
                let meta = collector.metadata();
                let normal_interval = match meta.strategy {
                    RefreshStrategy::Fixed(d) => d,
                    RefreshStrategy::OnDemand => return,
                };

                loop {
                    let active_tab = visibility_rx.borrow().clone();
                    let is_visible = collector.is_visible(&active_tab);
                    let interval = if is_visible {
                        normal_interval
                    } else {
                        tokio::time::Duration::from_secs(30)
                    };

                    let mut timer = tokio::time::interval(interval);
                    // First tick is immediate, so we skip it if we're just resetting the interval
                    timer.tick().await;

                    tokio::select! {
                        _ = timer.tick() => {
                            if let Ok(output) = collector.collect(provider.as_ref(), None).await {
                                let _ = tx.send(output);
                            }
                        }
                        _ = visibility_rx.changed() => {
                            // Restart loop with new interval
                        }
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
                ConfigCommand::UpdateVisibility(tab) => {
                    let _ = self.visibility_tx.send(tab);
                }
            }
        }
    }
}
