# Security Policy

## Supported Versions

| Version | Supported |
|---|---|
| 0.1.x (latest) | ✅ Active development |
| < 0.1.0 | ❌ No backports |

Security fixes are applied to the latest release only. We recommend always running the most recent version.

## Reporting a Vulnerability

**Please do NOT report security vulnerabilities through public GitHub issues, discussions, or pull requests.**

Instead, please report vulnerabilities privately by using **GitHub Security Advisories**:

👉 [**Report a vulnerability via GitHub**](https://github.com/jeetjawale/sysman/security/advisories/new)

### What to include

- A description of the vulnerability and its potential impact
- Steps to reproduce or a proof-of-concept
- Affected version(s)

*Note: I am currently the sole maintainer of this project, but I take security seriously and will do my best to acknowledge your report within 48 hours and work with you to release a fix.*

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
