# Contributing to sysman

Thank you for your interest in contributing to sysman! This guide covers everything you need to get started.

## Prerequisites

- **Rust** — stable toolchain (edition 2024, ≥ 1.85.0). Install via [rustup](https://rustup.rs/).
- **Linux** — sysman is Linux-first. Most collectors depend on `/proc`, `/sys`, and systemd.
- **cargo-deny** — for dependency auditing:
  ```bash
  cargo install cargo-deny
  ```

### Optional (for full feature testing)

| Tool | Package (Debian/Ubuntu) | Package (Fedora) |
|---|---|---|
| `lm-sensors` | `lm-sensors` | `lm_sensors` |
| `smartmontools` | `smartmontools` | `smartmontools` |
| Docker | [docs.docker.com](https://docs.docker.com/engine/install/) | [docs.docker.com](https://docs.docker.com/engine/install/) |
| `nvidia-smi` | NVIDIA driver package | NVIDIA driver package |

## Development Setup

```bash
# Clone the repository
git clone https://github.com/jeetjawale/sysman.git
cd sysman

# Build in debug mode
cargo build

# Run the TUI
cargo run

# Run a CLI command
cargo run -- summary
cargo run -- processes --limit 5
```

## Running Tests & Lints

Before submitting any PR, **all four checks must pass**:

```bash
# 1. Format check
cargo fmt --all -- --check

# 2. Lint check (warnings are errors)
cargo clippy -- -D warnings

# 3. Run all tests (unit + integration)
cargo test --verbose

# 4. Dependency audit (license + advisories)
cargo deny check
```

These are the same checks that run in CI (`.github/workflows/ci.yml`).

### Auto-formatting

```bash
# Apply formatting fixes
cargo fmt --all
```

## Branch Naming

Use prefixed branch names from `main`:

| Prefix | Use Case | Example |
|---|---|---|
| `feature/` | New features or tabs | `feature/disk-health-notifications` |
| `fix/` | Bug fixes | `fix/service-scroll-overflow` |
| `refactor/` | Code restructuring (no behavior change) | `refactor/split-app-state` |
| `perf/` | Performance improvements | `perf/reduce-snapshot-allocations` |
| `docs/` | Documentation only | `docs/gpu-tab-keybindings` |
| `chore/` | Tooling, CI, dependency updates | `chore/update-ratatui-030` |
| `test/` | Adding or fixing tests | `test/systemd-collector-mocks` |

## Commit Messages

We follow [Conventional Commits](https://www.conventionalcommits.org/):

```
<type>(<scope>): <description>

[optional body]

[optional footer]
```

### Types

| Type | When |
|---|---|
| `feat` | New feature or capability |
| `fix` | Bug fix |
| `refactor` | Code change that neither fixes a bug nor adds a feature |
| `perf` | Performance improvement |
| `test` | Adding or updating tests |
| `docs` | Documentation changes |
| `style` | Formatting, whitespace (no logic change) |
| `chore` | Build, CI, dependency updates |

### Scopes (based on this project)

`cli`, `tui`, `collectors`, `ui`, `config`, `scheduler`, `containers`, `systemd`, `netstat`, `procs`, `storage`, `logs`, `host`, `theme`, `ci`

### Examples

```
feat(collectors): add disk temperature collector via hwmon

fix(ui): prevent process table crash on empty snapshot

perf(scheduler): skip container polling when tab is not visible

refactor(procs): extract suspicious-process checks into standalone module

docs: add GPU prerequisites to README

chore(ci): add cargo-deny advisory check step
```

## Pull Request Workflow

1. **Fork** the repository and clone your fork.
2. **Create a branch** from `main` using the naming convention above.
3. **Make your changes** — keep PRs focused on a single concern.
4. **Run all checks** locally (fmt, clippy, test, deny).
5. **Push** your branch and open a Pull Request against `main`.
6. **Fill in the PR template** — describe what changed, why, and how you tested it.
7. **Respond to review feedback** — maintainers may request changes.
8. **Squash-merge** — PRs are squash-merged to keep history clean.

### PR Size Guidelines

- **Small PRs** (< 300 lines) are reviewed faster and merged sooner.
- If a feature is large, split it into incremental PRs.
- Each PR should compile, pass tests, and be independently useful.

## Code Review Checklist

Reviewers (and self-reviewers) should verify:

- [ ] Code compiles without warnings (`cargo clippy -- -D warnings`)
- [ ] All tests pass (`cargo test`)
- [ ] New logic has unit tests where feasible
- [ ] No `unsafe` code (the project has zero `unsafe` — keep it that way)
- [ ] External commands go through `CommandProvider`, not direct `std::process::Command`
- [ ] New collectors implement the `Collector` trait and register in the `Scheduler`
- [ ] UI changes follow the existing `Theme` color system (no hardcoded colors)
- [ ] Platform-specific code is gated with `cfg!(target_os = "linux")`
- [ ] Error paths degrade gracefully (show "unavailable", don't panic)
- [ ] No secrets, credentials, or API keys committed
- [ ] Documentation updated if user-facing behavior changed

## Coding Standards

### Patterns established in this codebase

- **Provider pattern** — all external command execution goes through `CommandProvider` (defined in `src/collectors/provider.rs`). Never call `std::process::Command` directly. This enables testability via `MockProvider`.
- **Graceful degradation** — collectors must handle missing tools, permission errors, and non-Linux hosts without panicking. Return empty data or `None`.
- **Adaptive polling** — collectors declare a `RefreshStrategy` (fixed interval or on-demand). The `Scheduler` adjusts frequency based on tab visibility.
- **Payload diffing** — collectors compare output to previous snapshots and return `None` payloads when data hasn't changed, avoiding redundant UI updates.
- **Theme system** — all UI colors come from `Theme` (defined in `src/theme.rs`). Don't use hardcoded `Color::Rgb(...)` values in UI modules.
- **Cancellation** — background tasks use `CancellationToken` for clean shutdown.

### Rust conventions

- Follow standard Rust naming: `snake_case` for functions/variables, `CamelCase` for types.
- Use `anyhow::Result` for fallible functions in the application layer.
- Use `thiserror` for typed errors in the collector/plugin layer.
- Prefer `if let` chains over deeply nested `match` blocks.
- Keep modules focused — one collector per file, one UI tab per file.

### Adding a new collector

1. Create `src/collectors/your_collector.rs`.
2. Define your data row struct(s).
3. Implement the `Collector` trait (see `containers.rs` or `systemd.rs` for examples).
4. Register it in `App::new()` via `scheduler.add_collector(Arc::new(YourCollector))`.
5. Add a config toggle in `enabled_plugins` if it's optional.
6. Create corresponding UI in `src/ui/your_tab.rs`.

### Adding a new CLI command

1. Add a variant to the `Command` enum in `src/cli.rs`.
2. Add the match arm in `src/commands.rs`.
3. Add integration tests in `tests/cli_integration.rs`.

## Reporting Issues

### Bugs

Use the [Bug Report template](https://github.com/jeetjawale/sysman/issues/new?template=bug_report.md). Include:

- Steps to reproduce
- Expected vs actual behavior
- Output of `sysman system` (for environment details)
- sysman version (`sysman --version`)

### Feature Requests

Use the [Feature Request template](https://github.com/jeetjawale/sysman/issues/new?template=feature_request.md). Explain:

- The problem you're trying to solve
- Your proposed solution
- Alternatives you've considered

## Documentation

- **README.md** — project overview, installation, usage
- **Help tab** (`?` in the TUI) — per-tab keybinding reference
- **Code comments** — document non-obvious logic, especially in collectors that parse external tool output
- **This file** — contributor workflow

When adding features, update the README and Help tab if the feature is user-facing.

## Community

By participating in this project, you agree to abide by the [Code of Conduct](CODE_OF_CONDUCT.md).

Thank you for helping make sysman better!
