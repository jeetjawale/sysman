mod animation;
mod app;
mod cli;
pub(crate) mod collectors;
mod commands;
mod config;
mod event;
mod theme;
mod ui;
pub(crate) mod view;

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
