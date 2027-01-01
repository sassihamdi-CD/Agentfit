## What changed

<!-- Concise summary and the user-visible problem it solves. -->

## Why

<!-- Link issue / evidence. For diagnostic changes, include the observed vs expected values. -->

## How tested

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] Added/updated tests for the change
- [ ] TUI change: added/updated `TestBackend` coverage and regenerated screenshots if needed
- [ ] Docs / JSON schema updated if behavior or output changed

<!-- Paste the actual test summary and any real-PTY / platform verification. -->

## Safety checklist

- [ ] No new network destinations beyond the configured Ollama endpoint
- [ ] No secrets, real configs or personal paths added to fixtures/screenshots
- [ ] Repair changes keep backup → atomic write → validate → rollback guarantees
- [ ] JSON output changes are additive within schema `1.x` (or discussed first)

## Platform impact

<!-- Note if this affects Windows/macOS paths, process spawning or packaging. -->
