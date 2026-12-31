# Changelog

All notable changes to AgentFit are documented here. The format is based on
[Keep a Changelog](https://keepachangelog.com/), and this project follows
semantic versioning while pre-1.0 (`0.x` may change the additive JSON schema).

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
