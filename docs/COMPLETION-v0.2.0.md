# AgentFit v0.2.0 — Interactive Terminal Experience Completion Report

Date: 2026-12-31 · Branch worktree: `~/Desktop/agentfit` · Commit: v0.2.0

## 1. Architecture implemented

The diagnostic engine stays in `agentfit-core`; the terminal is a thin
presentation/orchestration layer in the `agentfit` binary crate.

```text
crates/agentfit-core/src/
  progress.rs            Stage enum + Progress sink (new; no logic)
  engine.rs              run_doctor (unchanged behavior) + run_doctor_with_progress
  ollama/inventory.rs    collect_report + collect_report_with_progress
  opencode/config.rs     load_configuration + analyze_loaded split (analyze preserved)
  ...existing rules/fix/report/model modules (unchanged)

crates/agentfit/src/
  main.rs                Clap CLI; optional subcommand; TTY detection; fallback help
  tui/
    mod.rs               Terminal init/restore, panic hook, event loop, action execution
    app.rs               App state, Screen enum, pure key state-machine, worker messages
    theme.rs             ANSI palette + Unicode/ASCII symbol sets + NO_COLOR/AGENTFIT_ASCII
    widgets.rs           Header/footer, key hints, word-wrap, scroll view, modals
    report.rs            Plain-English report block model + Markdown export + explanations
    render.rs            Menu, progress, dashboard, finding detail, report, about, export
    render_flows.rs      Models, test picker/running/result, OpenCode, fixes, diff, confirm, result
    worker.rs            Background threads + current-thread Tokio runtimes + channel messages
    tests.rs             19 deterministic state/render tests (Ratatui TestBackend)
```

Separation guarantees:

- **State/navigation** (`app.rs`) is pure and returns an `Action`; it performs
  no IO and contains no diagnostic rules.
- **Rendering** (`render*.rs`, `widgets.rs`) only reads `App` and core types.
- **Operations** (`worker.rs`) call existing core functions
  (`run_doctor_with_progress`, `run_test_command`, `apply_plan`). The TUI never
  re-implements context math, rules, JSON parsing or repair safety.

## 2. Screens and workflows completed

All eight menu items perform their real action:

1. **Run full diagnosis** — nine-stage progress screen driven by real engine
   stage events (environment → Ollama version → installed models → running
   context → OpenCode install → config layers → compatibility → problems →
   report). No fabricated percentages.
2. **Test model tool-calling** — installed-model picker → running spinner →
   result with native-call vs content-JSON / decline / empty / truncated /
   malformed / multiple-call explanations and the native-vs-OpenCode scope
   notice.
3. **Inspect Ollama models and runtime** — name, size, parameter/quant, native
   context, live allocation, VRAM, capabilities and context advice.
4. **Inspect OpenCode configuration** — file layers/status, default model,
   compaction, providers/models/limits, limitations.
5. **Review diagnostic report** — scrollable plain-language report
   (overall, system, AI environment, models, OpenCode, problems with
   what/why/next, repairs, limitations); **e** exports Markdown to a confirmed
   path. No raw JSON in the normal view.
6. **Review and apply recommended fixes** — recommendation list → exact
   unified diff → **y/N** confirmation → existing backup/validate/rollback
   engine → success/failure + backup/rollback display.
7. **About** — version, scope, privacy, CLI equivalents.
8. **Exit** — clean terminal restore.

Plus dashboard summary cards and a navigable findings list/detail, toasts,
modals, resize handling, narrow-width layouts and context-sensitive footer
hints. Esc goes back; **q** backs out / quits at the menu; Ctrl+C always
restores the terminal.

## 3. New dependencies and justification

Only two direct dependencies were added to the binary crate:

- `ratatui = "0.29"` — retained-mode terminal layout/widgets and the
  `TestBackend` used by deterministic render tests.
- `crossterm = "0.28"` — raw mode, alternate screen, key events and resize.

Both are the standard stable Rust TUI stack and share the same Crossterm
version. No new core dependencies, no network/telemetry/cloud crates. The
existing Tokio runtime is reused inside short-lived worker threads.

## 4. Tests executed and actual results

Commands run on Linux x86_64, Rust 1.100.1:

```text
cargo fmt --all -- --check                                   PASS
cargo clippy --workspace --all-targets -- -D warnings        PASS
cargo test --workspace
  tui unit .................. 19 passed
  CLI integration ...........  8 passed
  agentfit-core unit ........ 86 passed
  doctor/fix integration .... 10 passed
  mock Ollama integration ... 11 passed
  TOTAL ..................... 134 passed, 0 failed
```

New TUI tests cover menu wrap/activation, Ctrl+C, diagnosis gating and
completion routing, worker failure messages, dashboard→detail navigation,
model-test connection failure, repair cancel/confirm/apply-failure/success
rendering, empty states for every screen, wide (140×44) and narrow (42×12)
rendering, long-report scroll clamping, all-nine-stage progress, export input,
and ASCII fallback/wrapping. CLI test covers the non-TTY no-subcommand
fallback (help, exit 0, no alternate-screen escape).

Real PTY verification: the release binary was driven under `tmux` against the
live local Ollama (four models present). Captures in `docs/screenshots/` show
the menu, real dashboard (6 findings), plain report, fix list, a real diff
preview (not applied), model/runtime list, and a **PASS** native tool probe on
`qwen2.5:3b-instruct` (count 1, valid args). No configuration was modified
during capture.

## 5. Cross-platform behavior

- Uses only cross-platform APIs (`crossterm`, `ratatui`, `std::fs`,
  `std::thread`).
- Terminal restore runs on normal exit, returned error and via a panic hook;
  raw mode and the alternate screen are always left.
- Symbols/colors degrade via `NO_COLOR`, `AGENTFIT_NO_COLOR`,
  `AGENTFIT_ASCII`, `TERM=dumb`; meaning is always carried by text labels.
- Path handling uses `PathBuf`; the repair symlink resolution and atomic
  same-directory rename are Unix-verified. Windows rename semantics were
  reviewed (replace-existing move) but **not executed on a Windows runner** —
  listed as a remaining limitation.

## 6. Known limitations

- Interactive TUI was verified on Linux only; Windows/macOS compile paths use
  the same APIs but were not run here.
- The TUI report viewer is line-scroll based; very long diffs clip
  horizontally (standard diff behavior) rather than horizontal scrolling.
- The Markdown export path defaults to the current directory and asks for
  confirmation; there is no native file picker.
- Background workers are bounded by core timeouts; quitting mid-request
  detaches a worker that ends when its bounded call returns (process exit
  terminates it). Duplicate workers are prevented by a job guard.
- The TUI does not expose every CLI flag (custom `--config`, `--ollama-url`,
  `--json`); those remain available on the command line. The TUI uses
  environment/default discovery.
- Context memory advice remains a heuristic (see `LIMITATIONS.md`).

## 7. Exact commands to launch and test

```bash
cd ~/Desktop/agentfit

# Interactive (real terminal)
cargo run --release
#   or after install:  agentfit

# Non-interactive CLI (unchanged)
agentfit doctor
agentfit doctor --json
agentfit test qwen2.5-coder:3b
agentfit fix --dry-run
agentfit fix --apply

# Full quality gate
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Deterministic TUI tests only
cargo test -p agentfit --bin agentfit tui::

# Reproduce screenshots (requires tmux + local Ollama)
bash /tmp/opencode/capture_shots.sh   # helper used during development
```

Non-TTY behavior: `agentfit` with piped stdin/stdout prints help and exits 0;
`agentfit doctor` remains the scriptable diagnosis entry point.
