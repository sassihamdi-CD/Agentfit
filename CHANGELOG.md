# Changelog

All notable changes to AgentFit are documented here. The format is based on
[Keep a Changelog](https://keepachangelog.com/), and this project follows
semantic versioning while pre-1.0 (`0.x` may change the additive JSON schema).

## [0.3.2] — 2027-01-02

### Added

- Configurable `agentfit test` probe generation:
  - `--max-tokens N` (default `1024`, positive integer) maps to
    Ollama `options.num_predict`.
  - `--think off|on|auto` (default `off`): `off` sends `"think": false`,
    `on` sends `"think": true`, `auto` omits the field.
  - The probe still uses `temperature: 0`, `stream: false`, the same harmless
    `agentfit_ping` tool and the same required `message` argument.
- Core `ProbeOptions` / `ThinkMode` types,
  `build_probe_request_with_options` and `run_tool_test_with_options` /
  `run_test_command_with_options`. Existing `build_probe_request`,
  `run_tool_test` and `run_test_command` signatures are preserved and use the
  new defaults.
- Explicit tri-state probe verdict (`pass` / `fail` / `inconclusive`) as a
  backward-compatible `outcome` field on `ToolTestReport` plus a
  `ToolTestReport::verdict()` helper. Reports now also record `max_tokens` and
  `think_mode`.
- Distinct CLI exit code `3` for an inconclusive (`truncated`) probe; `0`
  pass, `2` fail, `1` usage/runtime error are unchanged.
- Tests for request serialization of all three think modes and token mapping,
  default options, prose-accompanying-valid-call, length-truncated incomplete
  native call vs valid call, verdict mapping, text/JSON reporting, the TUI
  inconclusive state, CLI flag validation and the exit-code-3 path.

### Changed

- Default probe token budget raised from `256` to `1024` to avoid truncating
  thinking-capable models before the native call is emitted.
- `done_reason = "length"` without a complete valid native tool call is now
  classified **INCONCLUSIVE** (stable `error_kind = "truncated"` preserved),
  including the case of a present-but-incomplete single native entry. A
  complete valid native call still passes. Truncation is no longer presented
  as proof the model lacks tool-calling support.
- Text report and TUI result screen show PASS / FAIL / INCONCLUSIVE, the
  effective `max_tokens`/`think` configuration, and re-run guidance.
- README and `docs/JSON_SCHEMA.md` document the new flags, fields, exit code
  and the unchanged Ollama-native-only scope boundary.

## [0.3.1] — 2027-01-01

### Fixed

- Pin Linux GNU release builds to Ubuntu 22.04 x86_64 and ARM64 runners and
  enforce a GLIBC 2.35 maximum before packaging.
- Use current macOS 15 Intel and Apple Silicon runner labels in CI/release
  workflows.
- Correct the pinned-version Linux/macOS installer example so overrides are
  passed to the installer process.
- Handle null/empty Windows user PATH values and compare normalized entries
  before adding the install directory.
- Correct release-report links and the README terminal version example.

## [0.3.0] — 2027-01-01

Public-release readiness: first-launch experience, safety hardening,
cross-platform release engineering and contributor/security documentation.
The diagnostic engine, JSON schema and CLI/exit-code contract are unchanged.

### Added

- **Automatic read-only discovery on first interactive launch.** Bare
  `agentfit` on a TTY now shows a branded Welcome screen and starts the same
  nine-stage diagnosis automatically, then opens the dashboard. Esc skips to
  the menu; startup errors are shown in the recoverable progress view and the
  menu remains usable. No writes, downloads or extra network requests.
- **Dashboard integrations strip** with live Ollama version/model/loaded
  counts and OpenCode version/config-file counts.
- **Export overwrite protection:** exporting Markdown to an existing path now
  opens an explicit overwrite confirmation (`y/Enter` / `n/Esc`) instead of
  silently replacing the file.
- **Bounded configuration reads** (`fsutil`, 16 MiB cap, regular-file check)
  used by discovery and the apply re-read guard.
- **Regression tests** for the stale-plan concurrent-modification guard and
  for export overwrite/new-file/missing-parent behavior; first-launch and
  export-confirm state tests. Total **149 tests passing**.
- **Release engineering:** tag-driven GitHub Actions release workflow building
  Linux x86_64/ARM64, Windows x86_64 and macOS arm64/x86_64 archives with
  aggregated `SHA256SUMS`; user installers `scripts/install.sh` and
  `scripts/install.ps1` (checksum-verified, user-local, no admin);
  `scripts/package-release.sh`.
- **CI:** separate fmt/clippy lint job, native test matrix
  (Linux/Windows/macOS arm64+Intel), and a `cargo audit` + `cargo deny`
  security job; `deny.toml` and `.cargo/audit.toml` policy.
- **Documentation:** `ARCHITECTURE.md`, `CONTRIBUTING.md`, `docs/INSTALL.md`,
  `docs/AUDIT-v0.3.0.md`, `docs/RELEASE-READINESS-v0.3.0.md`, issue/PR
  templates, refreshed `SECURITY.md`, and new Welcome/overwrite screenshots
  plus sanitized real-PTY `docs/screenshots/live/` captures.

### Security

- Audited Git history: the full provider key was never committed; a key prefix
  that briefly appeared in an early redaction test was scrubbed from public
  history (the working tree was already clean). Key rotation recommended.
- `cargo audit`: no known vulnerable versions; four transitive
  unmaintained/unsound *warnings* (via `ratatui 0.29` and the chrono
  maintenance notice) are documented and ignored with rationale in
  `deny.toml`/`.cargo/audit.toml`. `cargo deny check` passes.

### Notes

- Only Linux x86_64 was hands-on verified by the maintainer for this release;
  the other four targets are CI-built/tested and ship only after the release
  workflow succeeds. See `docs/RELEASE-READINESS-v0.3.0.md`.

## [0.2.1] — 2027-01-01

Terminal UX and visual-polish release. No diagnostic logic, JSON schema or
CLI behavior changed; this is presentation, layout and test-coverage work on
top of the v0.2.0 TUI.

### Changed

- **Readability/contrast:** primary text now uses the terminal's default
  foreground (readable on dark *and* light backgrounds) instead of fixed
  grey; secondary metadata uses the `DIM` attribute. Semantic colors
  (success/warning/error/info) are applied consistently and reserved for
  status. Selected list/menu rows render with a solid reversed + bold bar and
  a `▸`/`>` marker, replacing the low-contrast accent-bold selection.
- **Branding:** every screen shares a three-row header with a spaced
  `A G E N T F I T` wordmark, the product tagline and a right-aligned
  `✓ LOCAL-ONLY` privacy badge plus version. The menu details panel opens with
  a short welcome line and a local-only assurance.
- **Dashboard hierarchy:** new assessment banner gives a one-line verdict,
  the single highest-priority problem and one explicit next action above the
  count cards. Finding rows are two-line (wrapped title + dim diagnostic ID).
- **Finding/report ordering:** every finding now leads with its human title,
  then *What happened*, *Why it matters*, *Recommended action*; severity and
  the diagnostic ID (plus location) are secondary metadata at the end. The
  same ordering applies to the Markdown/plain report model.
- **Tool-test result:** always shows the exact `Category: <error_kind>` and
  safe `Detail:` text; distinguishes native success, content-encoded call,
  decline, empty, truncation, multiple calls, bad arguments, missing required
  arguments, wrong name, timeout, connect, HTTP/API error and decode.
  Connectivity/server categories
  display an explicit "infrastructure issue, not model incompatibility"
  notice. The native-Ollama vs OpenCode end-to-end scope disclaimer is
  retained.
- **Responsive layout:** long descriptions, file paths and identifiers wrap
  instead of clipping; the repair diff supports both vertical and **horizontal
  scrolling (←/→ or h/l)**. The model inspector is a wide master–detail layout
  and stacks on narrow terminals. The menu keeps all eight items visible down
  to 42 columns with a compact description strip. Block titles were shortened
  (shortcuts live in the context footer) to avoid border clipping.
- **Toasts:** transient messages render in a dedicated full-width reversed
  bar reserved in the layout instead of overlaying list/report rows.
- **About** is now scrollable; the export path field scrolls horizontally and
  shows the full wrapped destination.

### Added

- Deterministic screenshot generator (ignored test
  `generate_screenshots`) producing 13 reviewed captures at 132×44, 44×22,
  42×16, 48×26 and an ASCII fallback, from committed fixtures — no TTY or
  Ollama needed.
- New TUI tests for horizontal diff-scroll keys and for success/content/
  timeout tool-result rendering; the finding-detail test now asserts the
  title→what→why→action→metadata order. Total **136 tests passing**.
- `docs/COMPLETION-v0.2.1.md` polish report and refreshed
  `docs/screenshots/` set + index.

### Verification

- `cargo fmt --all -- --check` clean.
- `cargo clippy --workspace --all-targets -- -D warnings` clean.
- `cargo test --workspace`: 136 passed, 0 failed.
- Release binary exercised in a real `tmux` PTY against live local Ollama:
  menu → diagnosis → dashboard → finding → report → back → `q` exits `0`,
  no panic and terminal restored.

## [0.2.0] — 2026-12-31

Interactive terminal application (Ratatui + Crossterm) while preserving the
full command-line interface and the diagnostic engine. No new diagnostic
logic was added to the UI; it orchestrates the existing core API.

### Added

- **Interactive TUI** when running `agentfit` on a real TTY:
  - Branded header/footer with context-sensitive key hints, dark-terminal
    palette and explicit ASCII / `NO_COLOR` / `AGENTFIT_ASCII` fallbacks.
  - Eight-item main menu (diagnosis, tool test, Ollama inspection, OpenCode
    inspection, report, fixes, about, exit) with wrap-around navigation.
  - Guided diagnosis screen with the nine real stages driven by a new core
    progress sink (`agentfit_core::progress::{Stage, Progress}`); no invented
    percentages.
  - Results dashboard with critical/high/warning/fixable cards and a
    navigable findings list with plain-English detail (what / why / next).
  - Scrollable plain-language report viewer (no raw JSON in the normal view)
    with Markdown export to a user-entered path.
  - Ollama model/runtime inspector and an interactive model picker that runs
    the existing native tool-call probe, with result classification
    explanations (native call vs content-encoded JSON vs decline / empty /
    truncated / malformed).
  - Safe repair workflow: recommendation list → exact diff preview →
    confirmation → existing backup/validate/rollback engine → result screen.
  - About screen, toasts, modals, resize handling and narrow-width layouts.
- **Responsive worker model:** diagnosis/test/apply run on short-lived worker
  threads with their own Tokio runtimes and a bounded channel; keyboard input
  is never blocked. Terminal is restored on exit and on panic; Ctrl+C handled.
- **Non-TTY safety:** with no subcommand and piped stdin/stdout, AgentFit
  prints standard help and exits 0 instead of entering raw/alternate-screen
  mode. All existing subcommands and exit codes are unchanged.
- Core: `run_doctor_with_progress`, staged Ollama collection and a split
  configuration load/analyze pipeline (behavior-preserving).
- 27 new TUI/state/render tests (menu/keys/transitions, TestBackend renders
  at 132×44 and 42×12, empty states, worker failures, repair confirm/failure,
  export input) plus a non-TTY CLI test. Total **134 tests passing**.
- `docs/screenshots/` real tmux captures of the seven main screens.

### Notes

- The TUI is presentation/orchestration only; all rules, context math,
  repair safety and JSON schema remain in `agentfit-core`.
- No new third-party runtime dependencies beyond `ratatui` and `crossterm`
  (the existing Tokio runtime is reused by workers).

## [0.1.2] — 2026-12-31

Correctness and release hardening. No new product features or dependencies.

### Fixed

- **Configuration precedence documentation matched the implementation.**
  Corrected the README and crate-level docs, which previously listed the system
  layer first in a "lowest → highest" list. The verified order is now documented
  consistently across README, `LIMITATIONS.md`, code comments and tests:
  global → `OPENCODE_CONFIG` file → direct project configs (farthest→closest)
  → `.opencode` configs (farthest→closest) → system.
- **`OPENCODE_CONFIG` semantics.** It was previously treated as an
  explicit-only bypass like `--config`; it is now modeled as an extra config
  layer between global and project, matching OpenCode v2.6.7
  `opencode debug config` source ordering. `--config` / `AGENTFIT_CONFIG` remain
  explicit-only. The inferred `OPENCODE_CONFIG` rank is reported as a limitation
  because OpenCode's public docs do not specify it.
- **Strict tool-call count.** The synthetic probe now requires **exactly one**
  native `message.tool_calls` entry. Multiple calls (including valid + invalid
  combinations) fail with `multiple_tool_calls`; previously extra calls were
  silently ignored via `.first()`.
- **Repair symlink safety.** `agentfit fix` now resolves a symlinked config path
  and writes/backs up the real target in its own directory; the symlink itself
  is no longer replaced by a regular file. Temp files use a unique
  pid+nanos name (no fixed-name collisions), are synced before rename, and the
  parent directory is fsynced best-effort after the atomic rename.
- **Verbose redaction gaps.** Redactor now also covers URL userinfo
  (`https://user:pass@host`), query/header/env assignments
  (`?api_key=…`, `x-api-key: …`, `API_KEY=…`), in addition to JSON fields,
  Bearer tokens and `sk-*` keys.

### Changed

- Context increase assessment wording now explicitly labels `probably_safe` as a
  **heuristic memory-headroom estimate, not a guarantee**, and states the native
  window is a hard ceiling rather than an automatically achievable/optimal
  setting. JSON reports carry a new `estimate_disclaimer` field.
- Tool reports include `native_tool_call_count`; text output shows the raw
  count and a verbose-output warning.
- JSON schema docs updated for the new layer, error kind and fields.

### Tests

- Precedence: full seven-layer sequence test, `OPENCODE_CONFIG` rank test,
  `.json` vs `.jsonc` same-directory ordering test.
- Tool calls: multiple valid calls, valid+invalid combination,
  multiple-with-malformed, and exact-one count tests.
- Repair: symlink-resolver unit tests and an end-to-end symlink apply/rollback
  integration test; temp-path uniqueness test.
- Redaction: URL userinfo, query parameter, env/header assignment and
  word-boundary tests.
- Context: disclaimer/heuristic wording regression test.
- **Total: 114 tests passing** (`cargo test --workspace`); `cargo fmt --all
  -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` clean.

## [0.1.1] — 2026-12-31

Tool-calling diagnostic investigation against a real `qwen2.5-coder:3b`.

- New `tool_call_in_content` classification plus `model_declined`,
  `empty_response`, `truncated`; verbose redacted raw request/response.
- Context allocation facts: native vs Modelfile `num_ctx` vs live `/api/ps`
  allocation, fp16 KV-cache estimate and RAM/VRAM safety assessment.
- Root cause documented in `docs/INVESTIGATION-v0.1.1.md`: the model emits the
  call as bare JSON in `message.content` without the `<tool_call>` wrapper, so
  Ollama never populates native `tool_calls`.
- 96 tests passing.

## [0.1.0] — 2026-12-30

First working version: environment/Ollama/OpenCode detection, JSONC + precedence
config analysis, context/limit/model/provider/compaction rules, synthetic tool
probe, text + stable JSON reports, and safe `fix --dry-run/--apply` with
timestamped backups, validation and rollback.
