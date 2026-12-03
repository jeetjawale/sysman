# sysman

sysman is a Linux system monitor written in Rust. Its terminal dashboard shows CPU, memory, GPU, disk, and network activity alongside processes, services, containers, and logs. The CLI prints one-shot reports and manages systemd services.

## Getting started

From the repository root with a current stable Rust toolchain installed, run the dashboard with Cargo.

```sh
cargo run --locked --release
```

Use `Tab` and `Shift+Tab` to move between tabs, `?` for keyboard shortcuts, and `q` to quit. Press `s` on Overview to open settings.

To put the binary on your path and run individual reports:

```sh
cargo install --locked --path .
sysman summary
sysman system
sysman memory
sysman disks
sysman processes --sort memory --limit 5
sysman services --state failed
sysman service ssh status
```

Run `sysman --help` for the command list or `sysman processes --help` for sorting and limits.

## Data and permissions

The core metrics come from `sysinfo`, `/proc`, and `/sys`. Some views also read from local tools. Services and journal logs use `systemctl` and `journalctl`, network details use `ip` and `ss`, containers use Docker or Podman, and GPU telemetry uses `nvidia-smi` or `rocm-smi`.

Process, service, container, and firewall actions change the running system. Some tools retry permission failures with non-interactive `sudo -n`. The command list is in [the command provider](src/collectors/provider.rs).

## Settings

The dashboard creates `$XDG_CONFIG_HOME/sysman/config.toml` on first launch, or `~/.config/sysman/config.toml` when that variable is unset. The refresh interval controls how often the dashboard updates its history and status line. It is measured in milliseconds. Alert thresholds are percentages.

```toml
refresh_rate_ms = 1000
enabled_plugins = ["containers", "systemd"]

[thresholds]
cpu_high = 85.0
mem_high = 90.0
disk_high = 95.0

[theme]
brand_color = "#8B5CF6"
```

## How it works

[CLI dispatch](src/lib.rs) routes one-shot commands to [the report handlers](src/commands.rs). In dashboard mode, the [scheduler](src/collectors/scheduler.rs) polls collectors and updates a shared system snapshot. Core metrics and logs run by default. The settings panel can toggle the container and systemd collectors. The [app loop](src/app/mod.rs) handles keyboard input and refreshes the [view models](src/view/mod.rs). The process table, its detail pane, and actions on the highlighted process all use the same sorted and filtered rows. [Ratatui views](src/ui/mod.rs) draw the active tab.

## Local checks

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-features
```

[MIT license](LICENSE) · Jeet Jawale
