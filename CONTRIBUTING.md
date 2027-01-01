# Contributing to AgentFit

Thanks for helping make local AI coding setups easier to diagnose and repair.
This guide covers the development setup, quality bar and pull-request process.

## Ground rules

- AgentFit is a **local, read-only-first** tool. Discovery must not modify
  user files, download models, or contact anything except the configured
  local Ollama endpoint.
- Diagnostic rules, context math and repair safety belong in
  `agentfit-core`. The TUI is presentation/orchestration only and must not
  re-implement engine logic.
- Never commit real API keys, tokens or personal configuration. Test fixtures
  use obviously fake values (for example `sk-test-FAKE…`).

## Development setup

Requirements:

- Rust stable (the workspace pins edition 2024; Rust ≥ 1.85, developed on
  1.100).
- Optional: [`tmux`](https://github.com/tmux/tmux) for real-PTY checks,
  [`cargo-audit`](https://github.com/rustsec/rustsec) and
  [`cargo-deny`](https://github.com/EmbarkStudios/cargo-deny) for dependency
  checks.

```bash
git clone https://github.com/sassihamdi-CD/Agentfit.git
cd agentfit
cargo build --workspace
```

## Required checks

Before opening a PR, all of these must pass:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo audit        # optional locally; runs in CI
cargo deny check   # optional locally; runs in CI
```

Do not silence a clippy warning with `#[allow]` unless there is a concrete
reason and a short comment explaining it.

## Project layout

See [`ARCHITECTURE.md`](ARCHITECTURE.md) for the crate/module map, data flow
and safety invariants. In short:

- `crates/agentfit-core/` — engine, Ollama/OpenCode access, rules, fixes,
  reports.
- `crates/agentfit/src/` — CLI (`main.rs`) and the Ratatui TUI (`tui/`).
- `fixtures/` — committed Ollama/OpenCode JSON used by tests.
- `docs/` — user docs, JSON schema, audit/release reports and screenshots.

## Adding or changing a diagnostic rule

1. Add the rule and stable finding ID in `agentfit-core`.
2. Include evidence (observed vs expected values) and concrete remediation.
3. Add a fixture and a unit/integration test that fails without the rule.
4. If the finding is auto-fixable, add a planner change, the comment-preserving
   edit, and apply/rollback coverage.
5. Add the plain-English *why it matters* text in `tui/report.rs`.
6. If the JSON shape changes, update `docs/JSON_SCHEMA.md` (additive within
   `1.x`; breaking changes require a schema/version discussion).

## TUI changes

- Keep state transitions in `App::handle_key` pure; side effects return as
  `Action` and run in `tui/mod.rs` / `tui/worker.rs`.
- Add a `TestBackend` test for new navigation, empty states and failure paths.
- Respect `NO_COLOR`, `AGENTFIT_NO_COLOR`, `AGENTFIT_ASCII` and narrow widths.
- Regenerate the deterministic screenshots when a screen changes:

  ```bash
  cd crates/agentfit
  AGENTFIT_WRITE_SCREENSHOTS=1 \
    cargo test --bin agentfit generate_screenshots -- --ignored --nocapture
  ```

  The generator forces the Unicode theme for canonical captures; the ASCII
  fallback is captured separately. Do not commit real-operator captures that
  contain home paths or keys.

## Commit and PR style

- Use focused commits with a short imperative subject
  (`fix: …`, `feat: …`, `docs: …`, `test: …`, `ci: …`, `security: …`).
- PR description should explain **why**, the user-visible change, how it was
  tested, and any platform limitations.
- Include terminal output or updated screenshots for TUI changes.
- By contributing you agree your work is licensed under the repository's MIT
  license.

## Security reports

Please do **not** open public issues for vulnerabilities. Follow
[`docs/SECURITY.md`](docs/SECURITY.md) and use GitHub's private vulnerability
reporting.

## Release process

Maintainers: see [`docs/RELEASE-HARDENING-v0.3.1.md`](docs/RELEASE-HARDENING-v0.3.1.md)
for the current distribution baseline and release gates, and
[`docs/RELEASE-READINESS-v0.3.0.md`](docs/RELEASE-READINESS-v0.3.0.md)
for the original public-release procedure and its historical verification.
