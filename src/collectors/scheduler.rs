use std::sync::Arc;
use tokio::sync::mpsc;
use crate::collectors::{Collector, CollectorOutput, RefreshStrategy, provider::CommandProvider};

pub struct Scheduler {
    collectors: Vec<Box<dyn Collector>>,
    provider: Arc<dyn CommandProvider>,
    output_tx: mpsc::UnboundedSender<CollectorOutput>,
}

impl Scheduler {
    pub fn new(provider: Arc<dyn CommandProvider>) -> (Self, mpsc::UnboundedReceiver<CollectorOutput>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (
            Self {
                collectors: Vec::new(),
                provider,
                output_tx: tx,
            },
            rx,
        )
    }

    pub fn add_collector(&mut self, collector: Box<dyn Collector>) {
        self.collectors.push(collector);
    }

    pub async fn start(self) {
        for collector in self.collectors {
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
