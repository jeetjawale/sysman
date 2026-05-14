## Type of Change

- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)
- [ ] ✨ New feature (non-breaking change that adds functionality)
- [ ] 💥 Breaking change (fix or feature that would cause existing functionality to change)
- [ ] ⚡ Performance improvement
- [ ] ♻️ Refactor (no behavior change)
- [ ] 📝 Documentation update
- [ ] 🧪 Test addition or update
- [ ] 🔧 Chore (CI, dependencies, tooling)

## Description

<!-- What does this PR do? Why is it needed? -->

## Related Issues

<!-- Link any related issues: Fixes #123, Relates to #456 -->

## Changes Made

<!-- List the specific changes. Be concise but precise. -->

-
-
-

## Testing Done

- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo clippy -- -D warnings` passes
- [ ] `cargo test --verbose` passes
- [ ] `cargo deny check` passes (if dependencies changed)
- [ ] Manual testing performed (describe below)

<details>
<summary>Manual testing details</summary>

<!-- How did you verify this works? Which tabs/commands did you test? -->

</details>

## Code Quality Checklist

- [ ] No `unsafe` code introduced
- [ ] External commands use `CommandProvider` trait (not direct `std::process::Command`)
- [ ] UI colors use the `Theme` system (no hardcoded `Color::Rgb(...)`)
- [ ] Linux-specific code gated with `cfg!(target_os = "linux")`
- [ ] Error paths degrade gracefully (no panics on missing tools or permission errors)
- [ ] New public types/functions have doc comments
- [ ] No secrets, credentials, or API keys committed

## Screenshots / Recordings

<!-- For UI changes, include before/after screenshots or asciinema recordings. Delete this section if not applicable. -->

## Breaking Changes

<!-- If this is a breaking change, describe what breaks and how users should adapt. Delete this section if not applicable. -->
