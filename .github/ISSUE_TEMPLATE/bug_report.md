---
name: Bug Report
about: Report a bug to help improve sysman
title: '[BUG] '
labels: bug
assignees: ''
---

## Describe the Bug

A clear and concise description of what the bug is.

## Steps to Reproduce

1. Run `sysman ...` (or launch the TUI)
2. Navigate to tab '...'
3. Press key '...'
4. See error / unexpected behavior

## Expected Behavior

What you expected to happen.

## Actual Behavior

What actually happened. Include any error messages, status bar text, or terminal output.

## Screenshots / Recordings

If applicable, add screenshots or terminal recordings (e.g. via [asciinema](https://asciinema.org/)) to help explain the problem.

## Environment

Please complete the following:

- **OS & distro**: (e.g. Ubuntu 24.04, Fedora 41, Arch Linux)
- **Kernel**: (run `uname -r`)
- **sysman version**: (run `sysman --version`)
- **Rust version** (if built from source): (run `rustc --version`)
- **Terminal emulator**: (e.g. Alacritty, kitty, GNOME Terminal, tmux)
- **TERM value**: (run `echo $TERM`)

<details>
<summary>Output of <code>sysman system</code> (click to expand)</summary>

```
Paste the output of `sysman system` here
```

</details>

## Affected Area

Which part of sysman is affected?

- [ ] TUI — Overview tab
- [ ] TUI — CPU tab
- [ ] TUI — Memory tab
- [ ] TUI — Processes tab
- [ ] TUI — Network tab
- [ ] TUI — Disk tab
- [ ] TUI — GPU tab
- [ ] TUI — Services tab
- [ ] TUI — Containers tab
- [ ] TUI — Logs tab
- [ ] TUI — Hardware tab
- [ ] TUI — Settings overlay
- [ ] CLI command (`sysman summary`, `sysman processes`, etc.)
- [ ] Configuration / config.toml
- [ ] Build / compilation
- [ ] Other (describe below)

## Additional Context

- Does the issue happen every time, or intermittently?
- Did this work in a previous version?
- Are you running as root or a regular user?
- Any relevant system tools missing? (`docker`, `systemctl`, `nvidia-smi`, etc.)
