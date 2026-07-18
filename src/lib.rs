pub mod animation;
pub mod app;
pub mod cli;
pub mod collectors;
pub mod commands;
pub mod config;
pub mod event;
pub mod theme;
pub mod ui;
pub mod view;

use anyhow::Result;
use clap::Parser;
use cli::Command;
use collectors::Snapshot;
use std::sync::{Arc, RwLock};

pub async fn run() -> Result<()> {
    let cli = cli::Cli::parse();
    match cli.command {
        None | Some(Command::Tui) => {
            let snapshot = Arc::new(RwLock::new(Snapshot::default()));
            app::run(snapshot).await
        }
        Some(command) => commands::execute(command).await,
    }
}
