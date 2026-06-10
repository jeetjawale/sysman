<p align="center">
  <h1 align="center">sysman</h1>
  <p align="center">
    A powerful, Linux-first system monitoring and management TUI + CLI
  </p>
</p>

<p align="center">
  <a href="https://github.com/jeetjawale/sysman/actions/workflows/ci.yml">
    <img src="https://github.com/jeetjawale/sysman/actions/workflows/ci.yml/badge.svg" alt="CI">
  </a>
  <a href="https://opensource.org/licenses/MIT">
    <img src="https://img.shields.io/badge/License-MIT-blue.svg" alt="License: MIT">
  </a>
  <a href="https://crates.io/crates/sysman">
    <img src="https://img.shields.io/crates/v/sysman.svg" alt="Crates.io">
  </a>
  <a href="https://www.rust-lang.org">
    <img src="https://img.shields.io/badge/Rust-edition_2024-orange.svg" alt="Rust">
  </a>
</p>

---

`sysman` is a terminal-based system monitor and manager built in Rust. It provides both an interactive TUI dashboard with 12 focused tabs and a set of CLI one-shot commands for quick system inspection. Designed for Linux systems, it collects data from `/proc`, `/sys`, `sysinfo`, and over 20 external system tools to give you deep visibility into processes, services, containers, network connections, disks, GPUs, logs, and hardware.

## Features

All features below are implemented and derived from the actual codebase.

### Interactive TUI Dashboard

- **Overview** — system health summary with CPU, memory, swap, disk, and network gauges; load average; uptime; top CPU/memory offenders; system status analysis
- **CPU** — per-core usage with history sparklines, frequency/governor, context switch rate, thermal throttle count, temperature graph
- **Memory** — RAM/swap usage with history, cached memory, PSI pressure metrics (avg10/avg60), page fault rates, memory leak suspects (growth-streak heuristic)
- **Processes** — sortable/filterable table (CPU, memory, PID, name); view modes (flat, tree, user, service, container); dynamic tree depth toggling (`+`/`-`); group separators; batch multi-select (`Space`); kill (`SIGTERM`/`SIGKILL`), renice, CPU pinning; per-PID drill-down: open files, open ports, cmdline, environment, memory maps, CPU history sparklines; suspicious process detection (deleted exe, temp-dir launch, name masquerading)
- **Network** — per-interface cards (state, MAC, MTU, IP addresses, RX/TX rates); active connections table (TCP/UDP via `ss`); connection state filters; per-process bandwidth estimates; suspicious connection flags (SYN pending, high-risk ports, uncommon external ports); kill connection / block IP (via `iptables`/`ufw`); built-in tools: DNS lookup, ping, traceroute, HTTP probe
- **Disk** — mounted partitions with usage bars and inode counts; disk I/O rates (read/write per device); async directory size explorer with configurable depth; large file finder; S.M.A.R.T. health status (via `smartctl`)
- **GPU** — NVIDIA (`nvidia-smi`) and AMD (`rocm-smi`) device telemetry: utilization, VRAM, temperature, power draw, fan speed; history graphs; per-process GPU memory table
- **Services** — systemd service listing with state filters (running/failed/all) and counts; batch multi-select (`Space`); start/stop/restart/enable/disable/mask/unmask actions; per-service journal logs; failure diagnostics (exit code, restart count, last error line)
- **Containers** — Docker and Podman container stats (CPU, memory, net I/O, block I/O, PIDs); start/stop/restart actions; per-container log viewer
- **Logs** — aggregated viewer across journalctl, syslog, and dmesg; source selector; level filtering (error/warn/info); regex search with highlighting and match navigation (`n`/`N`); time-based filtering (`t`); autoscroll; error-spike detection window
- **Hardware** — CPU model/arch/cache, temperatures (`sensors` or `/sys/class/thermal`), GPU info, battery/power status, logged-in users, login history, SSH sessions, failed login attempts, firewall status (ufw/firewalld/iptables), security modules (SELinux/AppArmor)
- **Help** — full keybinding reference organized by tab; configuration guide
- **Settings** — in-TUI settings overlay to adjust refresh rate, alert thresholds, and enable/disable plugins (containers, systemd); changes persist to config file

### CLI Commands

```
sysman                     Launch the interactive TUI (default)
sysman tui                 Launch the interactive TUI
sysman summary             High-level system health summary
sysman system              Detailed host and OS information
sysman memory              RAM and swap usage
sysman disks               Mounted partitions with capacity
sysman processes           Top processes (--limit N, --sort cpu|memory|pid|name)
sysman services            Systemd services (--state running|failed|all, --limit N)
sysman service <name> <action>   Control a service (status|start|stop|restart)
```

### Architecture

- **Plugin-based collector system** — trait-based `Collector` interface with `Scheduler` managing async polling. Each collector declares its own refresh strategy and priority. The scheduler adjusts polling frequency based on tab visibility (active tab = normal interval, background = 30s).
- **Provider abstraction** — all external commands run through a `CommandProvider` trait. Production uses `RealProvider` (real subprocesses with automatic `sudo -n` retry for privileged tools). Tests use `MockProvider` for deterministic fault injection.
- **Payload diffing** — collectors compare current output against previous snapshots and emit `None` payloads (no-change signal) to skip redundant UI updates.
- **Graceful shutdown** — `CancellationToken`-based lifecycle ensures all background tasks (scheduler, collectors, disk scanners) are cleanly cancelled on exit.
- **Adaptive refresh** — fast-lane (every tick), medium-lane (every 5 ticks), and slow-lane (every 30 ticks) collection filters reduce system overhead.

### Under the Hood

- Zero `unsafe` code
- Single-binary with no runtime dependencies beyond system tools
- Release build: LTO, `opt-level = 3`, single codegen unit, panic = abort, stripped symbols
- TOML-based user configuration with XDG-compliant paths
- Custom dark theme engine with configurable brand color
- Animation system for UI transitions

## Tech Stack

| Component | Crate | Version |
|---|---|---|
| TUI framework | [ratatui](https://ratatui.rs) | 0.29 |
| Terminal backend | [crossterm](https://github.com/crossterm-rs/crossterm) | 0.29 |
| Async runtime | [tokio](https://tokio.rs) | 1.42 |
| CLI parser | [clap](https://clap.rs) | 4.5 |
| System info | [sysinfo](https://github.com/GuillaumeGomez/sysinfo) | 0.33 |
| Error handling | [anyhow](https://github.com/dtolnay/anyhow) + [thiserror](https://github.com/dtolnay/thiserror) | 1.0 / 2.0 |
| Serialization | [serde](https://serde.rs) + [toml](https://github.com/toml-rs/toml) | 1.0 / 0.8 |
| Regex | [regex](https://github.com/rust-lang/regex) | 1.11 |

## Prerequisites

- **Rust** — stable toolchain (edition 2024, requires ≥ 1.85.0). Tested on 1.94.1.
- **Linux** — the TUI and most collectors are Linux-specific (`/proc`, `/sys`, systemd, etc.)
- **Optional system tools** (for full functionality):

| Tool | Used For |
|---|---|
| `lm-sensors` (`sensors`) | Temperature readings |
| `smartmontools` (`smartctl`) | S.M.A.R.T. disk health |
| `docker` or `podman` | Container monitoring |
| `nvidia-smi` | NVIDIA GPU telemetry |
| `rocm-smi` | AMD GPU telemetry |
| `ss`, `ip` | Network connections and interfaces |
| `systemctl`, `journalctl` | Service management and logs |
| `tracepath` / `traceroute` | Network diagnostics |
| `curl` | HTTP probe tool |

> Missing tools degrade gracefully — affected tabs show "unavailable" rather than crashing.

## Installation

### Build from source

```bash
git clone https://github.com/jeetjawale/sysman.git
cd sysman
cargo build --release
```

The binary is at `target/release/sysman`.

### Install to PATH

```bash
cargo install --path .
```

### Install from crates.io

```bash
cargo install sysman
```

## Usage

### Launch the TUI

```bash
sysman
```

### Quick system check

```bash
# One-line health summary
sysman summary

# Detailed host info
sysman system

# Top 5 processes by memory
sysman processes --limit 5 --sort memory

# Failed systemd services
sysman services --state failed

# Restart a service
sysman service nginx restart
```

### Keyboard Navigation

| Key | Action |
|---|---|
| `1`–`9`, `0` | Jump to tab (Overview through Hardware) |
| `?` | Help tab |
| `Tab` / `Shift+Tab` | Next / previous tab |
| `h` / `l` or `←` / `→` | Previous / next tab |
| `j` / `↓` | Scroll down |
| `k` / `↑` | Scroll up |
| `gg` / `G` | Jump to top / bottom |
| `Space` | Toggle batch selection (Processes, Services) |
| `/` | Filter (Processes) or regex search (Logs) |
| `t` | Time-based filter (Logs) or tool parameters (Network) |
| `s` | Sort (Processes) / state filter (Services) / settings (other) |
| `q` | Quit |

See the **Help** tab (`?`) in the TUI for the complete per-tab keybinding reference.

## Configuration

sysman loads settings from `~/.config/sysman/config.toml` (or `$XDG_CONFIG_HOME/sysman/config.toml`). A default config is auto-generated on first run.

```toml
refresh_rate_ms = 1000

[thresholds]
cpu_high = 85.0
mem_high = 90.0
disk_high = 95.0

[theme]
brand_color = "#8B5CF6"

enabled_plugins = ["containers", "systemd"]
```

| Setting | Description | Default |
|---|---|---|
| `refresh_rate_ms` | UI refresh interval in milliseconds (500, 1000, 2000, 5000) | `1000` |
| `thresholds.cpu_high` | CPU usage % threshold for critical alerts | `85.0` |
| `thresholds.mem_high` | Memory usage % threshold for critical alerts | `90.0` |
| `thresholds.disk_high` | Disk usage % threshold for critical alerts | `95.0` |
| `theme.brand_color` | TUI accent color in hex format | `#8B5CF6` |
| `enabled_plugins` | Active background collectors | `["containers", "systemd"]` |

## Project Structure

```
sysman/
├── src/
│   ├── main.rs              # Entry point
│   ├── lib.rs               # Library root — CLI dispatch
│   ├── cli.rs               # Clap CLI definitions and subcommands
│   ├── commands.rs           # CLI one-shot command implementations
│   ├── app.rs               # TUI application state and event loop
│   ├── event.rs             # Keyboard event handler
│   ├── config.rs            # TOML configuration loading/saving
│   ├── theme.rs             # Color theme definitions
│   ├── animation.rs         # Animation state manager
│   ├── collectors/
│   │   ├── mod.rs           # Snapshot aggregator and shared utilities
│   │   ├── plugin.rs        # Collector trait and plugin types
│   │   ├── provider.rs      # CommandProvider trait (Real + Mock)
│   │   ├── scheduler.rs     # Async collector scheduler with adaptive polling
│   │   ├── host.rs          # Host info, hardware, GPU, security
│   │   ├── procs.rs         # Process collection and suspicious detection
│   │   ├── storage.rs       # Disk usage, I/O rates, SMART, directory scanning
│   │   ├── netstat.rs       # Network connections, bandwidth, diagnostics
│   │   ├── systemd.rs       # Systemd service management
│   │   ├── containers.rs    # Docker/Podman container stats
│   │   └── logs.rs          # Journal, syslog, dmesg collection
│   └── ui/
│       ├── mod.rs           # UI module exports
│       ├── dashboard.rs     # Overview tab
│       ├── cpu.rs           # CPU tab
│       ├── memory.rs        # Memory tab
│       ├── processes.rs     # Processes tab
│       ├── network.rs       # Network tab
│       ├── disks.rs         # Disk tab
│       ├── gpu.rs           # GPU tab
│       ├── services.rs      # Services tab
│       ├── containers.rs    # Containers tab
│       ├── logs.rs          # Logs tab
│       ├── hardware.rs      # Hardware tab
│       ├── help.rs          # Help tab
│       ├── settings.rs      # Settings overlay
│       ├── footer.rs        # Status bar
│       └── widgets.rs       # Reusable UI widgets
├── tests/
│   └── cli_integration.rs   # Integration tests for all CLI subcommands
├── Cargo.toml               # Package manifest and dependencies
├── Cargo.lock               # Locked dependency versions
├── deny.toml                # cargo-deny license and advisory config
└── .github/
    └── workflows/
        └── ci.yml           # CI pipeline (fmt, clippy, test, build, deny)
```

## Testing

```bash
# Run all tests (unit + integration)
cargo test

# Run with output
cargo test --verbose

# Run only integration tests
cargo test --test cli_integration

# Lint checks
cargo fmt --all -- --check
cargo clippy -- -D warnings

# Dependency audit
cargo deny check
```

## Troubleshooting

| Problem | Solution |
|---|---|
| **Services tab shows "unavailable"** | Requires Linux with systemd. Check that `systemctl` is in PATH. |
| **Containers tab shows error** | Install Docker or Podman. Ensure your user is in the `docker` group or run with `sudo`. |
| **GPU tab shows "unavailable"** | Install `nvidia-smi` (NVIDIA) or `rocm-smi` (AMD). Ensure GPU drivers are loaded. |
| **Temperature readings missing** | Install `lm-sensors` and run `sudo sensors-detect`. Falls back to `/sys/class/thermal`. |
| **SMART health empty** | Install `smartmontools`. May require `sudo` for `smartctl` access. |
| **Permission denied errors** | sysman auto-retries privileged commands with `sudo -n`. Configure passwordless sudo for specific tools, or run sysman as root. |
| **Terminal rendering issues** | Ensure your terminal supports 24-bit color (truecolor). Try `TERM=xterm-256color`. |
| **High CPU usage from sysman itself** | Increase `refresh_rate_ms` in config (e.g., `2000` or `5000`). Disable unused plugins. |

## Roadmap

<!-- Derived from code TODO comments and architectural patterns -->

- [x] Animate metric cards with pulsing effect when values are critical
- [ ] Cross-platform support (macOS, Windows)
- [ ] `cargo publish` to crates.io
- [ ] Code coverage integration
- [ ] Release automation with GitHub Actions

## Contributing

Contributions are welcome! Please read the [Contributing Guide](CONTRIBUTING.md) before submitting a pull request.

## License

MIT License — see [LICENSE](LICENSE) for details.

Copyright (c) 2026 Jeet Jawale
