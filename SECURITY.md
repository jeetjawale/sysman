# Security Policy

## Supported Versions

| Version | Supported |
|---|---|
| 0.1.x (latest) | ✅ Active development |
| < 0.1.0 | ❌ No backports |

Security fixes are applied to the latest release only. We recommend always running the most recent version.

## Reporting a Vulnerability

**Please do NOT report security vulnerabilities through public GitHub issues, discussions, or pull requests.**

Instead, use **GitHub Security Advisories** to report vulnerabilities privately:

👉 [**Report a vulnerability**](https://github.com/jeetjawale/sysman/security/advisories/new)

### What to include

- A description of the vulnerability and its potential impact
- Steps to reproduce or a proof-of-concept
- Affected version(s)
- Any suggested fix (optional but appreciated)

## Response Timeline

| Stage | Target |
|---|---|
| Acknowledgment of report | **48 hours** |
| Initial assessment and severity classification | **5 business days** |
| Fix developed and tested | **30 days** (critical), **90 days** (moderate/low) |
| Public disclosure | After fix is released |

We will keep you informed throughout the process and credit you in the release notes (unless you prefer to remain anonymous).

## Coordinated Disclosure

We follow a coordinated disclosure process:

1. You report the vulnerability privately via GitHub Security Advisories.
2. We acknowledge receipt and begin assessment.
3. We develop and test a fix on a private branch.
4. We release the fix and publish a security advisory.
5. You are free to discuss the vulnerability publicly after the fix is released.

We ask that you **do not disclose the vulnerability publicly** until a fix has been released. We commit to working with you in good faith and resolving issues promptly.

## Security Architecture

### How sysman interacts with the system

sysman is a **read-mostly** tool that collects system data from:

- `/proc` and `/sys` filesystem reads (unprivileged)
- External CLI tools (`ss`, `df`, `smartctl`, `nvidia-smi`, `systemctl`, `journalctl`, `docker`, etc.) via controlled subprocess calls
- The `sysinfo` crate for cross-platform system data

### Privileged operations

sysman includes **write actions** that modify system state. These require appropriate permissions:

| Action | Tool Used | Risk |
|---|---|---|
| Kill process | `kill -KILL <pid>` | Terminates arbitrary process |
| Renice process | `renice <priority> <pid>` | Changes process scheduling |
| Pin CPU affinity | `taskset -pc <cores> <pid>` | Changes CPU affinity |
| Start/stop/restart service | `systemctl <action> <service>` | Controls systemd services |
| Enable/disable/mask service | `systemctl <action> <service>` | Changes service boot config |
| Start/stop/restart container | `docker`/`podman <action> <id>` | Controls container lifecycle |
| Kill network connection | `ss -K` | Terminates TCP flows |
| Block IP address | `iptables` / `ufw` | Modifies firewall rules |

### Automatic privilege escalation

When a command fails with a permission error, sysman automatically retries with `sudo -n` (non-interactive) for a curated list of tools. This means:

- If the user has passwordless sudo configured for these tools, they execute with elevated privileges.
- `sudo -n` never prompts for a password — it either succeeds silently or fails.
- The retry list is explicitly defined in `src/collectors/provider.rs`.

## Security Best Practices for Contributors

### Code

1. **Zero `unsafe`** — the codebase has no `unsafe` blocks. Keep it that way. If you believe `unsafe` is necessary, it requires explicit justification and review.

2. **No shell injection** — all external commands are executed via `tokio::process::Command` with explicit argument arrays. Never use shell expansion or string interpolation for command construction:
   ```rust
   // ✅ Correct — explicit args
   provider.run("systemctl", &["status", service_name]).await

   // ❌ Wrong — shell injection risk
   provider.run("sh", &["-c", &format!("systemctl status {}", service_name)]).await
   ```

3. **Validate external data** — output from external commands, `/proc` files, and `/sys` files should be parsed defensively. Use `.ok()`, `.unwrap_or_default()`, and `.parse::<T>().ok()` patterns. Never panic on malformed input.

4. **No secrets in code** — never commit API keys, passwords, tokens, or credentials. sysman has no authentication or network services — keep it that way.

5. **Dependency hygiene** — all dependencies are audited via `cargo-deny` (license allowlist + RUSTSEC advisory database). Run `cargo deny check` before adding new dependencies.

### Dependencies

- Keep the dependency tree minimal. Every new crate increases the attack surface.
- The `deny.toml` config enforces a license allowlist (MIT, Apache-2.0, Zlib, Unicode-3.0).
- RUSTSEC advisories are checked in CI via `cargo-deny-action`.
- When updating dependencies, verify the changelog for security-relevant changes.

### Runtime

- sysman runs with the permissions of the invoking user. Running as root gives full system access to all actions.
- The tool is designed for **local use on trusted machines**. It does not listen on network ports or accept remote input.
- Container and service actions are irreversible. The UI requires explicit user keypress for each destructive action.

## Known Limitations

- Network diagnostic tools (`ping`, `traceroute`, `curl`, DNS lookup) pass user-provided hostnames to external binaries. These hostnames come from interactive TUI input, not untrusted external sources.
- Service and container names are read from `systemctl` and `docker`/`podman` output, then passed back as arguments to those same tools. Maliciously-named services/containers could theoretically craft problematic arguments, but the argument-array execution model prevents shell injection.
- The `sudo -n` retry mechanism means the effective privilege level depends on the user's sudoers configuration, not sysman's intent.
