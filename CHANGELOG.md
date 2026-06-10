# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **TUI Dashboard** with 12 interactive tabs: Overview, CPU, Memory, Processes, Network, Disk, GPU, Services, Containers, Logs, Hardware, Help
- **CLI commands**: `summary`, `system`, `memory`, `disks`, `processes`, `services`, `service <name> <action>`
- **Process management**: kill (SIGTERM/SIGKILL), renice, CPU pinning, per-PID drill-down (open files, ports, cmdline, env, memory maps)
- **Batch Selection**: multi-select support (`Space`) for processes and services to apply bulk actions
- **Process views**: flat, tree (with dynamic depth toggling `+/-`), user-grouped, service-grouped, container-grouped with group separators
- **Sorting**: dynamic sorting by CPU, Memory, PID, Name, and User
- **Suspicious process detection**: deleted exe, temp-dir launch, name masquerading heuristics
- **Network monitoring**: per-interface stats (state, MAC, MTU, IP, RX/TX rates), active connections via `ss`, per-process bandwidth estimates
- **Network tools**: DNS lookup, ping, traceroute, HTTP probe — all built into the TUI
- **Network actions**: kill connection (`ss -K`), block IP (`iptables`/`ufw`)
- **Connection filters**: All, Established, Listen, Closing, Suspicious
- **Suspicious connection flags**: SYN pending, high-risk ports, uncommon external ports
- **Disk monitoring**: mounted partitions with usage bars, inode counts, disk I/O rates per device
- **Disk tools**: async directory size explorer with configurable depth, large file finder
- **S.M.A.R.T. health**: disk health status via `smartctl` (temperature, power-on hours, overall health)
- **GPU monitoring**: NVIDIA (`nvidia-smi`) and AMD (`rocm-smi`) device telemetry with history graphs and per-process GPU memory table
- **Systemd service management**: list with state filters/counts, start/stop/restart/enable/disable/mask/unmask actions, per-service journal logs, failure diagnostics
- **Container monitoring**: Docker and Podman stats (CPU, memory, net I/O, block I/O, PIDs), start/stop/restart actions, per-container log viewer
- **Logs viewer**: aggregated journalctl/syslog/dmesg viewer with source selector, level filtering, regex search with highlighting and match navigation, autoscroll, error-spike detection, and time-based filtering (`--since`)
- **Hardware info tab**: CPU model/arch/cache, temperatures, GPU details, battery/power, logged-in users, login/SSH history, failed logins, firewall status, SELinux/AppArmor
- **CPU deep metrics**: per-core usage with history sparklines, frequency/governor, context switch rate, thermal throttle count, temperature graph
- **Memory deep metrics**: PSI pressure (avg10/avg60), page fault rates (minor/major), memory leak suspects (growth-streak heuristic)
- **Plugin-based collector system**: `Collector` trait with `Scheduler` managing async polling, visibility-aware adaptive intervals, `CancellationToken` lifecycle
- **Provider abstraction**: `CommandProvider` trait with `RealProvider` (auto `sudo -n` retry) and `MockProvider` for testing
- **Payload diffing**: collectors skip redundant UI updates when data hasn't changed
- **Graceful shutdown**: `CancellationToken`-based clean cancellation of all background tasks
- **Adaptive refresh**: fast/medium/slow-lane collection filters to reduce system overhead
- **Settings overlay**: in-TUI settings to adjust refresh rate, alert thresholds, and enable/disable plugins (persisted to config file)
- **TOML configuration**: `~/.config/sysman/config.toml` with refresh rate, alert thresholds, theme color, and plugin toggles
- **Theme engine**: custom dark theme with configurable brand color (hex)
- **Animation system**: animation state manager for UI transitions
- **Diagnostic error mapping**: user-friendly error messages for common failures (permission denied, tool not found, D-Bus unavailable)
- **CI pipeline**: GitHub Actions with `cargo fmt`, `cargo clippy`, `cargo test`, `cargo build --release`, and `cargo-deny` audit
- **Integration tests**: 19 CLI integration tests covering all subcommands, flags, and edge cases
- **Release profile**: LTO, opt-level 3, single codegen unit, panic=abort, stripped symbols

### Security

- Prevented shell injection in `collect_large_files` by using explicit argument arrays
- Implemented auto-sudo fallback with `sudo -n` (non-interactive only) for privileged commands
- Added robust cgroup parsing to prevent path traversal in container ID detection
- Zero `unsafe` code throughout the entire codebase

[Unreleased]: https://github.com/jeetjawale/sysman/commits/main
