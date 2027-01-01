# Changelog

All notable changes to AgentFit are documented here. The format is based on
[Keep a Changelog](https://keepachangelog.com/), and this project follows
semantic versioning while pre-1.0 (`0.x` may change the additive JSON schema).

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
